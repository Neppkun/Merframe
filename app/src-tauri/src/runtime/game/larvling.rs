use std::sync::Arc;
use std::time::Duration;

use tauri::{AppHandle, Runtime};
use tracing::{debug, warn};
use wf_scan::LARVLING_TYPES;

use super::ticks;
use crate::overlay;
use crate::runtime::attach::attached_game;
use crate::runtime::blocking;
use crate::state::{AppState, lock, read};

const LARVLING_TICK: Duration = Duration::from_millis(500);
const ATTACH_RETRY: Duration = Duration::from_secs(10);
/// A script that moves while it is read can miss once; the Larvling is only gone after this many in a row.
const GONE_TICKS: u32 = 2;

async fn offered_weapon<R: Runtime>(
    app: &AppHandle<R>,
    state: &Arc<AppState>,
) -> anyhow::Result<Option<String>> {
    let owned = Arc::clone(state);
    let Some(game) = blocking("attach to the game", move || attached_game(&owned)).await else {
        return Ok(None);
    };
    let types = game?
        .read_screen(app, state, &LARVLING_TYPES)
        .await
        .unwrap_or_default();
    if types.is_empty() {
        return Ok(None);
    }

    let core = lock(&state.core);
    Ok(types
        .iter()
        .find_map(|name| core.adversary_weapon(name).map(str::to_owned)))
}

/// Shows the weapon a downed Kuva Larvling or Sister Candidate displays for as long as it displays it.
/// Nothing in the log marks when that starts or ends, so the script is watched while the game runs.
pub(crate) async fn larvling_task<R: Runtime>(app: AppHandle<R>, state: Arc<AppState>) {
    let mut tick = ticks(LARVLING_TICK);
    let mut shown: Option<String> = None;
    let mut missed = 0;
    let mut failing = false;
    loop {
        tick.tick().await;
        let watching = read(&state.status).pid.is_some()
            && overlay::enabled(&read(&state.settings), overlay::Kind::LarvlingWeapon);
        let mut offered = None;
        if watching {
            match offered_weapon(&app, &state).await {
                Ok(weapon) => {
                    failing = false;
                    offered = weapon;
                }
                Err(error) => {
                    if !std::mem::replace(&mut failing, true) {
                        warn!(?error, "Larvling weapon not read, trying again");
                    }
                }
            }
        }

        match offered {
            Some(weapon) => {
                missed = 0;
                if shown.as_ref() != Some(&weapon)
                    && overlay::on_larvling_weapon(&app, &state, &weapon)
                {
                    debug!(
                        item_type = weapon,
                        "Larvling or Candidate displays a weapon"
                    );
                    shown = Some(weapon);
                }
            }
            None if shown.is_some() => {
                missed += 1;
                if missed >= GONE_TICKS {
                    missed = 0;
                    shown = None;
                    overlay::on_larvling_gone(&app, &state);
                }
            }
            None => {}
        }

        if failing {
            tokio::time::sleep(ATTACH_RETRY).await;
        }
    }
}
