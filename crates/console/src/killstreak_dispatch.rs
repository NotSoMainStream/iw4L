use std::collections::VecDeque;

use asset_core::RuntimeProfile;
use frame::{FrameState, RuntimeRole};
use input_iw4::weapon_select::weapon_cycle_allowed;
use net::NetState;
use sim::ClientAction;

use crate::{CommandSpec, ConsoleCommand, ConsoleDomain, ConsoleRegistry};

const KILLSTREAK_ACTION_SLOT: usize = 3;
const PENDING_SECONDS: f32 = 5.0;

struct KillstreakCommand {
    command: &'static str,
    aliases: &'static [&'static str],
    label: &'static str,
    script_name: &'static str,
}

const KILLSTREAKS: &[KillstreakCommand] = &[
    KillstreakCommand {
        command: "uav",
        aliases: &[],
        label: "UAV",
        script_name: "uav",
    },
    KillstreakCommand {
        command: "care_package",
        aliases: &["airdrop"],
        label: "Care Package",
        script_name: "airdrop",
    },
    KillstreakCommand {
        command: "counter_uav",
        aliases: &["counter-uav", "counteruav"],
        label: "Counter-UAV",
        script_name: "counter_uav",
    },
    KillstreakCommand {
        command: "sentry_gun",
        aliases: &["sentry"],
        label: "Sentry Gun",
        script_name: "sentry",
    },
    KillstreakCommand {
        command: "predator_missile",
        aliases: &["predator"],
        label: "Predator Missile",
        script_name: "predator_missile",
    },
    KillstreakCommand {
        command: "precision_airstrike",
        aliases: &[],
        label: "Precision Airstrike",
        script_name: "precision_airstrike",
    },
    KillstreakCommand {
        command: "harrier_strike",
        aliases: &["harrier", "harrier_airstrike"],
        label: "Harrier Strike",
        script_name: "harrier_airstrike",
    },
    KillstreakCommand {
        command: "attack_helicopter",
        aliases: &["helicopter"],
        label: "Attack Helicopter",
        script_name: "helicopter",
    },
    KillstreakCommand {
        command: "emergency_airdrop",
        aliases: &["airdrop_mega"],
        label: "Emergency Airdrop",
        script_name: "airdrop_mega",
    },
    KillstreakCommand {
        command: "pave_low",
        aliases: &["pavelow", "helicopter_flares"],
        label: "Pave Low",
        script_name: "helicopter_flares",
    },
    KillstreakCommand {
        command: "stealth_bomber",
        aliases: &["stealth_airstrike"],
        label: "Stealth Bomber",
        script_name: "stealth_airstrike",
    },
    KillstreakCommand {
        command: "chopper_gunner",
        aliases: &["helicopter_minigun"],
        label: "Chopper Gunner",
        script_name: "helicopter_minigun",
    },
    KillstreakCommand {
        command: "ac130",
        aliases: &["ac_130", "ac-130"],
        label: "AC-130",
        script_name: "ac130",
    },
    KillstreakCommand {
        command: "emp",
        aliases: &[],
        label: "EMP",
        script_name: "emp",
    },
    KillstreakCommand {
        command: "nuke",
        aliases: &["tactical_nuke"],
        label: "Tactical Nuke",
        script_name: "nuke",
    },
];

fn lookup(name: &str) -> Option<&'static KillstreakCommand> {
    KILLSTREAKS
        .iter()
        .find(|entry| entry.command == name || entry.aliases.contains(&name))
}

pub(crate) struct PendingKillstreakCall {
    command: String,
    weapon: u32,
    expires_at: f32,
}

#[derive(Default)]
pub(crate) struct PendingKillstreakCalls(pub(crate) VecDeque<PendingKillstreakCall>);

impl PendingKillstreakCalls {
    pub(crate) fn clear(&mut self) {
        self.0.clear();
    }
}

pub(crate) fn register(registry: &mut ConsoleRegistry) {
    for entry in KILLSTREAKS {
        if registry.resolve(entry.command).is_some() {
            continue;
        }
        let mut spec = CommandSpec::new(entry.command).usage(format!(
            "call in {} (local multiplayer, needs cheats)",
            entry.label
        ));
        for alias in entry.aliases {
            spec = spec.alias(*alias);
        }
        registry.register(spec);
    }
}

pub(crate) fn route(
    commands: &[ConsoleCommand],
    frame: &FrameState,
    net: &mut NetState,
    console: &mut ConsoleDomain,
) {
    advance_pending(frame, net, console);

    for cmd in commands {
        let Some(entry) = lookup(&cmd.name) else {
            continue;
        };
        if !cmd.args.is_empty() {
            console.echo_line(format!("{}: takes no arguments", cmd.name));
            continue;
        }
        let local = net.local_present_client.0;
        let local_multiplayer = frame.role == RuntimeRole::Listen
            && net
                .authority_world
                .as_ref()
                .is_some_and(|world| world.0.runtime_profile() == RuntimeProfile::Multiplayer);
        if !local_multiplayer {
            console.echo_line(format!("{}: only local multiplayer matches", cmd.name));
            continue;
        }
        if net.presented.alive_player(local).is_none() {
            console.echo_line(format!("{}: spawn a class first", cmd.name));
            continue;
        }
        if net
            .authority_world
            .as_ref()
            .is_some_and(|world| !world.0.cheats_enabled())
        {
            console.echo_line(format!("{}: cheats are off", cmd.name));
            continue;
        }
        let Some(weapon) = net
            .authority_world
            .as_ref()
            .and_then(|world| world.0.killstreak_weapon(entry.script_name))
        else {
            console.echo_line(format!(
                "{}: {} is not available in this match",
                cmd.name, entry.label
            ));
            continue;
        };
        let Some(name) = sim::menu_response_field(entry.script_name) else {
            console.echo_line(format!("{}: reward name is too long", cmd.name));
            continue;
        };
        if let Err(error) = net
            .action_inbox
            .push(local, ClientAction::GiveKillstreak { name })
        {
            console.echo_line(format!("{}: {error}", cmd.name));
            continue;
        }
        console
            .pending_killstreak_calls
            .0
            .push_back(PendingKillstreakCall {
                command: cmd.name.clone(),
                weapon,
                expires_at: frame.time_real.elapsed_secs() + PENDING_SECONDS,
            });
        console.echo_line(format!("{}: calling in", cmd.name));
    }
}

fn advance_pending(frame: &FrameState, net: &mut NetState, console: &mut ConsoleDomain) {
    if console.pending_killstreak_calls.0.is_empty() {
        return;
    }
    let now = frame.time_real.elapsed_secs();
    let local = net.local_present_client.0;
    let Some(player) = net.presented.alive_player(local).copied() else {
        while let Some(call) = console.pending_killstreak_calls.0.pop_front() {
            console.echo_line(format!("{}: cancelled — player is not alive", call.command));
        }
        return;
    };
    let mut index = 0;
    while index < console.pending_killstreak_calls.0.len() {
        if now > console.pending_killstreak_calls.0[index].expires_at {
            let call = console
                .pending_killstreak_calls
                .0
                .remove(index)
                .expect("index checked");
            console.echo_line(format!(
                "{}: timed out waiting for the reward",
                call.command
            ));
            continue;
        }
        index += 1;
    }
    let slot = KILLSTREAK_ACTION_SLOT;
    if player.action_slot_type.get(slot) != Some(&1) {
        return;
    }
    let active = player.action_slot_param.get(slot).copied().unwrap_or(0);
    if active <= 0 || !player.weapons.contains(&active) {
        return;
    }
    let weapon = active as u32;
    let Some(index) = console
        .pending_killstreak_calls
        .0
        .iter()
        .position(|call| call.weapon == weapon)
    else {
        return;
    };
    let time = net.frame_clock.time();
    if !weapon_cycle_allowed(&player, time, net.weapon_select.time, 0, 0) {
        return;
    }
    net.weapon_select.index = weapon;
    net.weapon_select.mapped_index = weapon;
    net.weapon_select.time = time;
    input_iw4::set_ads(&mut net.action_input.client, false);
    console.pending_killstreak_calls.0.remove(index);
}
