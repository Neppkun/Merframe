use std::sync::OnceLock;

use wf_mem::{MemoryReader, read_u64_le};

use crate::Result;
use crate::lua::record::{FieldResult, LuaRecord};
use crate::lua::{LuaFunction, LuaState, LuaTable, LuaValue, read_userdata};
use crate::type_names::TypeNames;

pub(crate) const ELEMENTS: &str = "mElements";
pub(crate) const GRID_ELEMENTS: &str = "mUnfilteredElements";
pub(crate) const CLIP: &str = "mClipName";
pub(crate) const FULL_NAME: &str = "FullName";
pub(crate) const NAME: &str = "Name";
pub(crate) const COUNT: &str = "Count";
pub(crate) const FINGERPRINT: &str = "Fingerprint";
pub(crate) const ID: &str = "Id";
const TYPE_RECORD: usize = 8;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ScreenScriptShape {
    Absent,
    Pending,
    Changed(&'static str),
    Intact,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum GameScreenId {
    RelicRewards,
    RewardPick,
    RelicSelect,
    RelicPicker,
    RivenStation,
    RivenDialog,
    DucatKiosk,
    PortauMatch,
    Trade,
    VendorShop,
    Larvling,
}

pub struct GameScreen<T> {
    pub id: GameScreenId,
    pub(crate) function: &'static str,
    pub(crate) decode: fn(&mut ScreenScript<'_>) -> FieldResult<Option<T>>,
}

pub struct ScreenReader {
    memory: Box<dyn MemoryReader>,
    state: LuaState,
    type_names: OnceLock<TypeNames>,
}

impl ScreenReader {
    pub fn attach(memory: Box<dyn MemoryReader>) -> Result<Self> {
        let state = LuaState::locate(memory.as_ref())?;
        Ok(Self {
            memory,
            state,
            type_names: OnceLock::new(),
        })
    }

    pub fn holds(&self) -> bool {
        self.state.holds(self.memory.as_ref())
    }

    pub fn confirmed_relic(&self) -> Option<u64> {
        self.state
            .global(self.memory.as_ref(), "ThemedProjectionMgr_PrevProj")?
            .userdata()
    }

    pub fn sample<T>(&self, screen: &GameScreen<T>) -> (Option<T>, ScreenScriptShape) {
        let reader = self.memory.as_ref();
        let Some(table) = self.state.script_with(reader, screen.function) else {
            return (None, ScreenScriptShape::Absent);
        };

        let mut script = ScreenScript {
            state: &self.state,
            type_names: &self.type_names,
            function: screen.function,
            reader,
            table,
            shape: ScreenScriptShape::Intact,
        };
        match (screen.decode)(&mut script) {
            Ok(data) => (data, script.shape),
            Err(name) => (None, ScreenScriptShape::Changed(name)),
        }
    }

    pub fn read<T>(&self, screen: &GameScreen<T>) -> Option<T> {
        self.sample(screen).0
    }

    pub fn shape<T>(&self, screen: &GameScreen<T>) -> ScreenScriptShape {
        self.sample(screen).1
    }
}

pub(crate) struct ScreenScript<'a> {
    state: &'a LuaState,
    type_names: &'a OnceLock<TypeNames>,
    function: &'static str,
    pub reader: &'a dyn MemoryReader,
    pub table: LuaTable,
    shape: ScreenScriptShape,
}

impl<'a> ScreenScript<'a> {
    pub fn missing(&mut self, name: &'static str) {
        if !matches!(self.shape, ScreenScriptShape::Changed(_)) {
            self.shape = ScreenScriptShape::Changed(name);
        }
    }

    pub fn partial<T: Default>(&mut self, field: FieldResult<T>) -> T {
        field.unwrap_or_else(|name| {
            self.missing(name);
            T::default()
        })
    }

    pub fn pending(&mut self) {
        if self.shape == ScreenScriptShape::Intact {
            self.shape = ScreenScriptShape::Pending;
        }
    }

    pub fn shared(&self, name: &'static str) -> FieldResult<LuaTable> {
        self.state
            .shared(self.reader, name)
            .and_then(LuaValue::table)
            .ok_or(name)
    }

    pub fn upvalues(&self, function: LuaFunction) -> Vec<LuaValue> {
        self.state.upvalues(self.reader, function)
    }

    /// Names of the types on the stacks of the live coroutines that were started with the script's function.
    pub fn coroutine_types(&self) -> FieldResult<Vec<String>> {
        let function = self
            .table
            .field(self.reader, self.function)
            .and_then(LuaValue::function)
            .ok_or(self.function)?;
        let records: Vec<u64> = self
            .state
            .coroutine_values(self.reader, function)
            .into_iter()
            .filter_map(LuaValue::userdata)
            .filter_map(|object| read_u64_le(&read_userdata(self.reader, object)?, TYPE_RECORD))
            .collect();
        if records.is_empty() {
            return Ok(Vec::new());
        }

        let names = self.type_names().ok_or("type names")?;
        Ok(records
            .into_iter()
            .filter_map(|record| names.name(self.reader, record))
            .collect())
    }

    fn type_names(&self) -> Option<TypeNames> {
        if let Some(names) = self.type_names.get() {
            return Some(*names);
        }

        let names = TypeNames::locate(self.reader).ok().flatten()?;
        Some(*self.type_names.get_or_init(|| names))
    }

    pub fn locals(&self) -> Vec<LuaTable> {
        self.state.locals(self.reader, self.table)
    }

    pub fn records(&self) -> impl Iterator<Item = LuaRecord<'a>> + use<'a> {
        let reader = self.reader;
        self.locals()
            .into_iter()
            .map(move |local| local.record(reader))
    }

    pub fn shared_local(&self, name: &'static str) -> FieldResult<(LuaTable, Vec<LuaTable>)> {
        let live = self.shared(name)?;
        self.state
            .locals_sharing(self.reader, self.function, live)
            .map(|locals| (live, locals))
            .ok_or(name)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::DUCAT_KIOSK;
    use crate::lua::tests::Heap;

    #[test]
    fn unrelated_script() {
        let reader = Heap::with_scripts(|heap| vec![heap.table(&[])]).screens();
        assert_eq!(
            reader.sample(&DUCAT_KIOSK),
            (None, ScreenScriptShape::Absent)
        );
    }
}
