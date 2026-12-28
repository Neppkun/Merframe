use std::sync::Arc;

use tauri::{AppHandle, Runtime};

use super::{Kind, hide, show};
use crate::state::{AppState, lock};

pub(super) const SAMPLE_WEAPON: &str = "/Lotus/Weapons/Grineer/KuvaLich/LongGuns/Ogris/KuvaOgris";

/// Returns false while no inventory is loaded, as ownership is unknown then.
pub fn on_larvling_weapon<R: Runtime>(
    app: &AppHandle<R>,
    state: &Arc<AppState>,
    item_type: &str,
) -> bool {
    let Some(weapon) = lock(&state.core).larvling_weapon(item_type) else {
        return false;
    };
    show(app, state, Kind::LarvlingWeapon, |slots| {
        slots.larvling = Some(weapon);
    });
    true
}

pub fn on_larvling_gone<R: Runtime>(app: &AppHandle<R>, state: &Arc<AppState>) {
    hide(app, state, Kind::LarvlingWeapon);
}
