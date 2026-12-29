use std::time::Duration;

use frame::FrameState;

use crate::authority::runtime as auth;
use crate::client::frame_census as census;
use crate::client::presentation::entities;
use crate::client::presentation::entity_event_dispatch as ev;
use crate::client::presentation::projectiles;
use crate::client::runtime as client;
use crate::signon;
use crate::transport::master;
use crate::{AUTHORITY_MS, AuthorityClock, NetState};

// --- PreUpdate ---

pub fn pre_update_begin(frame: &FrameState, net: &mut NetState) {
    if !frame.role.runs_client() {
        return;
    }
    census::stamp_preupdate_edge::<0>();
    client::advance_cls_realtime(&mut net.client_realtime, &frame.time_real);
}

pub fn pre_update_arm_prediction(frame: &FrameState, net: &mut NetState) {
    if !frame.role.runs_client() || !frame.in_match() {
        return;
    }
    client::arm_listen_prediction(frame, net);
}

pub fn pre_update_match_boundary(frame: &mut FrameState, net: &mut NetState) {
    master::step_master_preupdate(frame, net);
    signon::drive_match_boundary(net);
}

pub fn pre_update_edge_1(frame: &FrameState) {
    if !frame.role.runs_client() {
        return;
    }
    census::stamp_preupdate_edge::<1>();
}

pub fn pre_update_receive(frame: &FrameState, net: &mut NetState) {
    if !frame.role.runs_client() || !frame.in_match() {
        return;
    }
    client::receive_ticks(net);
}

pub fn pre_update_signon(frame: &mut FrameState, net: &mut NetState) {
    if !frame.role.runs_client() {
        return;
    }
    signon::drive_client_admission_facts(frame, net);
    if frame.in_match() {
        signon::drive_map_loaded(frame, net);
        client::select_timeline(frame, net);
    }
    signon::drive_signon(frame, net);
    census::stamp_preupdate_edge::<2>();
}

// --- FixedUpdate ---

pub fn fixed_begin_and_advance(frame: &FrameState, net: &mut NetState) {
    if !auth::authority_should_tick(frame, net) {
        return;
    }
    auth::begin_fixed_span(net);
    auth::stamp_authority_edge::<0>();
    if frame.in_match() {
        auth::advance_authority_clock(net);
    }
    master::step_master_fixed_advance(net);
    auth::stamp_authority_edge::<1>();
}

pub fn fixed_step_and_fanout(frame: &mut FrameState, net: &mut NetState) {
    if !auth::authority_should_tick(frame, net) {
        return;
    }
    let live = frame.in_match();
    let dedicated = frame.role == frame::RuntimeRole::Dedicated;
    let gathers = live && !net.authority_world.is_away();
    if gathers {
        auth::ingress_authority(frame, net);
    }
    auth::stamp_authority_edge::<2>();
    if gathers {
        auth::gather_authority_input(frame, net, net.authority_clock);
    }
    auth::stamp_authority_edge::<3>();
    if live {
        auth::step_authority(frame, net);
    }
    auth::stamp_authority_edge::<4>();
    if live {
        auth::publish_server_tick(net);
    }
    master::step_master_fixed_snapshot(frame, net);
    auth::stamp_authority_edge::<5>();
    if live {
        if dedicated {
            entities::sync_authority_entities(net);
        }
        auth::fanout_loopback(frame, net);
    }
}

pub fn fixed_bookkeeping(frame: &FrameState, net: &mut NetState) {
    if !auth::authority_should_tick(frame, net) {
        return;
    }
    auth::stamp_authority_edge::<6>();
    if frame.in_match() {
        auth::apply_connection_faults(net);
        auth::retire_departed_peers(net);
        auth::authority_bookkeeping(net);
    }
    auth::stamp_authority_edge::<7>();
}

// --- Update ---

pub fn update_reconcile_begin(frame: &FrameState, net: &mut NetState) {
    if !frame.role.runs_client() {
        return;
    }
    census::stamp_client_edge::<2>();
    if frame.in_match() {
        client::reconcile_prediction(frame, net);
        entities::sync_client_entities(net);
        client::flush_bootstrap_applied(net);
    }
}

pub fn update_reconcile_events(frame: &FrameState, net: &mut NetState) {
    if !frame.role.runs_client() || !frame.in_match() {
        return;
    }
    projectiles::expire_predicted_projectiles(&frame.time, &mut net.centity_slots);
    client::replay_client_prediction(net);
    client::advance_cg_frame_clock(frame, net);
    ev::dispatch_entity_events(frame, net);
}

pub fn update_input(frame: &FrameState, net: &mut NetState) {
    if !frame.role.runs_client() {
        return;
    }
    if frame.in_match() {
        client::enforce_client_work_limits(net);
    }
    census::stamp_client_edge::<3>();
    if frame.in_match() {
        client::apply_weapon_switch_requests(net);
        client::sample_client_input(frame, net);
    }
}

pub fn update_edge_4(frame: &FrameState) {
    if !frame.role.runs_client() {
        return;
    }
    census::stamp_client_edge::<4>();
}

pub fn update_predict(frame: &FrameState, net: &mut NetState) {
    if !frame.role.runs_client() || !frame.in_match() {
        return;
    }
    client::predict_local_move(frame, net);
    ev::dispatch_owner_events(frame, net);
    client::publish_accepted_impacts(net);
}

pub fn update_send(frame: &FrameState, net: &mut NetState) {
    if !frame.role.runs_client() {
        return;
    }
    census::stamp_client_edge::<5>();
    if frame.in_match() {
        client::send_pending_commands(net);
    }
    census::stamp_client_edge::<6>();
}

fn steps_ahead(frame: &FrameState, net: &NetState) -> bool {
    frame.role == frame::RuntimeRole::Listen
        && !frame.headless
        && frame.in_match()
        && frame::visual_golden::tick_limit().is_none()
        && !frame.time_virtual.is_paused()
        && frame.time_virtual.relative_speed() > 0.0
        && auth::authority_should_tick(frame, net)
}

pub fn fixed_step_ready(frame: &FrameState, net: &mut NetState, due: u32) -> bool {
    !steps_ahead(frame, net) || net.authority_world.ready(due)
}

pub fn update_early_step(frame: &FrameState, net: &mut NetState) -> Option<AuthorityClock> {
    if !steps_ahead(frame, net) {
        return None;
    }
    let speed = frame.time_virtual.relative_speed();
    let until_due = Duration::from_millis(AUTHORITY_MS as u64)
        .saturating_sub(frame.time_fixed.overstep())
        .div_f32(speed);
    net.authority_world
        .should_depart(until_due, frame.time_real.delta())
        .then(|| net.authority_clock.next())
}

pub fn update_start_early_step(frame: &FrameState, net: &mut NetState, clock: AuthorityClock) {
    auth::ingress_authority(frame, net);
    auth::gather_authority_input(frame, net, clock);
    auth::depart_authority(net, clock);
}

pub fn update_publish_presented(frame: &FrameState, net: &mut NetState) {
    if !frame.role.runs_client() || !frame.in_match() {
        return;
    }
    client::publish_presented(frame, net);
}

pub fn update_edge_7(frame: &FrameState) {
    if !frame.role.runs_client() {
        return;
    }
    census::stamp_client_edge::<7>();
}

pub fn update_edge_8(frame: &FrameState) {
    if !frame.role.runs_client() {
        return;
    }
    census::stamp_client_edge::<8>();
}

pub fn update_edge_9(frame: &FrameState) {
    if !frame.role.runs_client() {
        return;
    }
    census::stamp_client_edge::<9>();
}

pub fn update_diag(net: &mut NetState) {
    master::step_master_diag(net);
}

pub fn update_edge_10(frame: &FrameState) {
    if !frame.role.runs_client() {
        return;
    }
    census::stamp_client_edge::<10>();
}
