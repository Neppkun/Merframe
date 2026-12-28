use crate::lua::record::FieldResult;
use crate::shape::{GameScreen, GameScreenId, ScreenScript};

/// Names of the types held by the running scripts of Kuva-enhanced enemies. The script keeps running while its
/// enemy lives, and a downed Kuva Larvling's holds the type of the weapon it displays in a local. Sister of
/// Parvos Candidates run the same script.
pub static LARVLING_TYPES: GameScreen<Vec<String>> = GameScreen {
    id: GameScreenId::Larvling,
    function: "KuvaEximusSetup",
    decode: held_types,
};

fn held_types(script: &mut ScreenScript<'_>) -> FieldResult<Option<Vec<String>>> {
    script.coroutine_types().map(Some)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::lua::tests::Heap;
    use crate::{ScreenReader, ScreenScriptShape};

    const SCYTHE: &str = "GrnKuvaLichScytheWeapon";
    const PAGE: u64 = 0x50_0000;
    const PAGE_INDEX: u32 = 3;
    const NAME_OFFSET: u32 = 0x20;
    const SCYTHE_ID: u32 = NAME_OFFSET << 16 | PAGE_INDEX;

    /// A wrapped type, as scripts hold it, whose record carries `name_id`.
    fn held_type(heap: &mut Heap, name_id: u32) -> u64 {
        let mut record = [0u8; 0x30];
        record[0x2c..].copy_from_slice(&name_id.to_le_bytes());
        let record = heap.blob(&record);
        let mut data = [0u8; 16];
        data[8..].copy_from_slice(&record.to_le_bytes());
        heap.userdata(&data)
    }

    fn game(running: impl FnOnce(&mut Heap, u64) -> Vec<u64>) -> ScreenReader {
        let mut page = vec![0u8; 0x100];
        page[NAME_OFFSET as usize..][..SCYTHE.len()].copy_from_slice(SCYTHE.as_bytes());
        Heap::with_scripts(|heap| {
            let entries: Vec<u8> = (0..8u32)
                .flat_map(|index| {
                    let page = if index == PAGE_INDEX {
                        PAGE
                    } else {
                        PAGE + 0x10_0000
                    };
                    [page.to_le_bytes(), 0x100u64.to_le_bytes()]
                })
                .flatten()
                .collect();
            let table = heap.blob(&entries);
            heap.image_pointer(table);
            heap.region(PAGE, page);

            let setup = heap.function_field(LARVLING_TYPES.function, &[]);
            let threads = running(heap, setup.2);
            heap.coroutines(threads);
            vec![heap.table(&[setup])]
        })
        .screens()
    }

    #[test]
    fn weapon_of_a_running_script() {
        let reader = game(|heap, setup| {
            let weapon = held_type(heap, SCYTHE_ID);
            vec![heap.coroutine(setup, &[weapon], &[])]
        });
        assert_eq!(reader.read(&LARVLING_TYPES), Some(vec![SCYTHE.to_owned()]));
    }

    #[test]
    fn values_past_the_stack_top_are_stale() {
        let reader = game(|heap, setup| {
            let weapon = held_type(heap, SCYTHE_ID);
            vec![heap.coroutine(setup, &[], &[weapon])]
        });
        assert_eq!(
            reader.sample(&LARVLING_TYPES),
            (Some(vec![]), ScreenScriptShape::Intact)
        );
    }

    #[test]
    fn other_scripts_and_unknown_names_are_ignored() {
        let reader = game(|heap, setup| {
            let weapon = held_type(heap, SCYTHE_ID);
            let unknown = held_type(heap, 0xffff_0000 | PAGE_INDEX);
            let other = heap.function_field("OnSomethingElse", &[]).2;
            vec![
                heap.coroutine(other, &[weapon], &[]),
                heap.coroutine(setup, &[unknown], &[]),
            ]
        });
        assert_eq!(reader.read(&LARVLING_TYPES), Some(vec![]));
    }
}
