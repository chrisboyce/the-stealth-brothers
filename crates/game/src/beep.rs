//! Audio check: pulling the left trigger plays a short tone. The tone is a WAV
//! generated in memory, so the test needs no asset files.

use bevy::audio::AudioSource;
use bevy::prelude::*;

const SAMPLE_RATE: u32 = 44_100;

pub fn plugin(app: &mut App) {
    app.add_systems(Startup, make_tone)
        .add_systems(Update, play_on_trigger);
}

#[derive(Resource)]
struct Tone(Handle<AudioSource>);

fn make_tone(mut commands: Commands, mut sources: ResMut<Assets<AudioSource>>) {
    let wav = tone_wav(660.0, 0.15);
    let handle = sources.add(AudioSource { bytes: wav.into() });
    commands.insert_resource(Tone(handle));
}

fn play_on_trigger(mut commands: Commands, tone: Res<Tone>, gamepads: Query<&Gamepad>) {
    if gamepads
        .iter()
        .any(|g| g.just_pressed(GamepadButton::LeftTrigger2))
    {
        commands.spawn((AudioPlayer(tone.0.clone()), PlaybackSettings::DESPAWN));
    }
}

/// A mono 16-bit PCM WAV of a sine tone with a short fade in and out.
fn tone_wav(freq: f32, seconds: f32) -> Vec<u8> {
    let n = (SAMPLE_RATE as f32 * seconds) as u32;
    let fade = (SAMPLE_RATE / 100) as f32; // 10 ms
    let data_len = n * 2;
    let mut out = Vec::with_capacity(44 + data_len as usize);
    out.extend_from_slice(b"RIFF");
    out.extend_from_slice(&(36 + data_len).to_le_bytes());
    out.extend_from_slice(b"WAVEfmt ");
    out.extend_from_slice(&16u32.to_le_bytes()); // fmt chunk size
    out.extend_from_slice(&1u16.to_le_bytes()); // PCM
    out.extend_from_slice(&1u16.to_le_bytes()); // mono
    out.extend_from_slice(&SAMPLE_RATE.to_le_bytes());
    out.extend_from_slice(&(SAMPLE_RATE * 2).to_le_bytes()); // byte rate
    out.extend_from_slice(&2u16.to_le_bytes()); // block align
    out.extend_from_slice(&16u16.to_le_bytes()); // bits per sample
    out.extend_from_slice(b"data");
    out.extend_from_slice(&data_len.to_le_bytes());
    for i in 0..n {
        let t = i as f32 / SAMPLE_RATE as f32;
        let env = (i as f32 / fade).min((n - i) as f32 / fade).min(1.0);
        let s = (t * freq * std::f32::consts::TAU).sin() * env * 0.4;
        out.extend_from_slice(&((s * i16::MAX as f32) as i16).to_le_bytes());
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wav_header_matches_length() {
        let wav = tone_wav(440.0, 0.1);
        assert_eq!(&wav[0..4], b"RIFF");
        let riff_len = u32::from_le_bytes(wav[4..8].try_into().unwrap());
        assert_eq!(riff_len as usize + 8, wav.len());
    }
}
