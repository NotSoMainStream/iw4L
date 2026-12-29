use frame::FrameState;
use net::NetState;

use crate::AudioState;
use crate::cue::CueHandle;
use crate::cue_execution::CueTrigger;
use crate::playback::trigger_tracked_cue;

struct TrackedSound {
    request_id: u64,
    completion_client: sim::ClientId,
    voice: CueHandle,
}

struct SilentSound {
    request_id: u64,
    completion_client: sim::ClientId,
    done: u32,
}

const SILENT_TICKS: u32 = 40;

#[derive(Default)]
pub(crate) struct ScriptSounds {
    silent: Vec<SilentSound>,
    pending: Vec<sim::ScriptAudioCommand>,
    voices: Vec<TrackedSound>,
}

pub(crate) fn update(
    frame: &FrameState,
    net: &mut NetState,
    audio: &mut AudioState,
    loading: Option<&assets::LoadingScreen>,
) {
    let Some(runtime) = audio.runtime.as_ref() else {
        return;
    };
    for event in net
        .svc_script_audio
        .read(&mut audio.svc_script_audio_sounds_cursor)
    {
        if let sim::ScriptAudioCommand::EntitySound { .. } = &event.0 {
            audio.script_sounds.pending.push(event.0.clone());
        }
    }
    let local = net.local_present_client.0;
    if audio.silent {
        let tick = net.authority_clock.tick;
        for command in std::mem::take(&mut audio.script_sounds.pending) {
            if let sim::ScriptAudioCommand::EntitySound {
                request_id,
                completion_client,
                ..
            } = command
                && completion_client == local
                && frame.role == frame::RuntimeRole::Listen
            {
                audio.script_sounds.silent.push(SilentSound {
                    request_id,
                    completion_client,
                    done: tick.wrapping_add(SILENT_TICKS),
                });
            }
        }
        audio.script_sounds.silent.retain(|sound| {
            tick.wrapping_sub(sound.done) >= u32::MAX / 2
                || net
                    .action_inbox
                    .push(
                        sound.completion_client,
                        sim::ClientAction::SoundDone {
                            request_id: sound.request_id,
                        },
                    )
                    .is_err()
        });
        return;
    }
    audio.script_sounds.voices.retain(|sound| {
        if sound.voice.primary_active() {
            return true;
        }
        if frame.role == frame::RuntimeRole::Replay || local != sound.completion_client {
            return false;
        }
        net.action_inbox
            .push(
                local,
                sim::ClientAction::SoundDone {
                    request_id: sound.request_id,
                },
            )
            .is_err()
    });
    if !audio.ready.0.is_ready() || loading.is_some_and(|s| !s.is_complete()) {
        return;
    }
    let Some(bank) = audio.sound_bank.as_ref() else {
        return;
    };
    for command in std::mem::take(&mut audio.script_sounds.pending) {
        let sim::ScriptAudioCommand::EntitySound {
            entity,
            request_id,
            alias,
            origin,
            completion_client,
            master,
        } = command
        else {
            continue;
        };
        let (namespace, alias) = crate::aliases::namespace_alias(&alias);
        let voice = trigger_tracked_cue(
            runtime,
            &mut audio.cue_feedback,
            CueTrigger {
                force_master: master,
                event: None,
                bank: bank.0.clone(),
                namespace,
                alias: alias.into(),
                bound: None,
                origin_inches: Some(origin),
                emitter: Some(u32::from(entity)),
                class: crate::SoundClass::World,
                pitch_scale: 1.0,
                volume_scale: 1.0,
                fallbacks: Vec::new(),
            },
        );
        audio.script_sounds.voices.push(TrackedSound {
            request_id,
            completion_client,
            voice,
        });
    }
}
