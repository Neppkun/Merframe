use wf_mem::{MemoryReader, read_u32_le, read_u64_le};

use crate::Result;
use crate::roots::{image_data, words};

const NAME_ID: u64 = 0x2c;
const PAGE: u64 = 0x1_0000;
const PAGE_ENTRY: usize = 16;
const FIRST_ENTRIES: usize = 8;
const MAX_NAME: usize = 128;

/// The game's table of type names: `(page, used length)` pairs of 64 KiB pages holding NUL-terminated names.
/// A name id is the offset in the page in its upper half and the page's table index in its lower half.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TypeNames(u64);

fn page_entry(entry: &[u8]) -> Option<(u64, u64)> {
    let page = read_u64_le(entry, 0)?;
    let used = read_u64_le(entry, 8)?;
    (page != 0 && page.is_multiple_of(PAGE) && (1..=PAGE).contains(&used)).then_some((page, used))
}

impl TypeNames {
    pub fn locate(reader: &dyn MemoryReader) -> Result<Option<Self>> {
        let image = image_data(reader, &reader.regions()?)?;
        let mut entries = [0u8; PAGE_ENTRY * FIRST_ENTRIES];
        Ok(image
            .iter()
            .flat_map(|region| words(&region.data))
            .map(|(_, pointer)| pointer)
            .filter(|pointer| *pointer != 0 && pointer.is_multiple_of(16))
            .find(|pointer| {
                reader.read_exact(*pointer, &mut entries).is_ok()
                    && entries
                        .as_chunks::<PAGE_ENTRY>()
                        .0
                        .iter()
                        .all(|entry| page_entry(entry).is_some())
            })
            .map(Self))
    }

    /// The name of a type record, without the folder it is in.
    pub fn name(self, reader: &dyn MemoryReader, record: u64) -> Option<String> {
        let mut id = [0u8; 4];
        reader
            .read_exact(record.checked_add(NAME_ID)?, &mut id)
            .ok()?;
        let id = read_u32_le(&id, 0)?;
        let index = u64::from(id & 0xffff);
        let offset = u64::from(id >> 16);

        let mut entry = [0u8; PAGE_ENTRY];
        reader
            .read_exact(self.0 + index * PAGE_ENTRY as u64, &mut entry)
            .ok()?;
        let (page, used) = page_entry(&entry)?;
        if offset >= used {
            return None;
        }

        let text = reader.read_vec(page + offset, MAX_NAME).ok()?;
        let len = text.iter().position(|byte| *byte == 0)?;
        String::from_utf8(text[..len].to_vec())
            .ok()
            .filter(|name| !name.is_empty())
    }
}
