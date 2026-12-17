//! Stage 1: the microphone gain, then the VAD cutting audio into utterances.

use crossbeam_channel::{Receiver, Sender};

use bd_core::{AudioSegment, LiveAudio};

use super::Cut;
use crate::gain::{InputGain, Raised};
use crate::{Awake, Input, Segmenting};

/// What the segmenter is given.
enum Feed<'a> {
    Audio(&'a [f32]),
    /// End the utterance in progress; the session goes on.
    Cut,
    /// End the session.
    End,
}

/// Stage 1: cut audio into utterances. Numbers segments over the pipeline's
/// life. When the session ends, the input closes, it goes to sleep or is woken
/// (voice wake switched counts) or a test starts or ends, cuts what is in
/// progress. With `live`, hands out each utterance's audio as it is spoken
/// ([`Cut::Live`]) for a streaming recognizer.
pub(super) fn segment(
    mut segmenter: Box<dyn Segmenting>,
    input: Receiver<Input>,
    out: Sender<Cut>,
    mut gain: InputGain,
    live: bool,
    mut voice_wake: bool,
) {
    let mut next_id = 0u64;
    let mut used = Raised { by: 1.0, gain: gain.clone() };
    let mut send_segments = |segs: Vec<AudioSegment>, used: &Raised, out: &Sender<Cut>| {
        for seg in segs {
            let _ = out.send(Cut::Segment(next_id, seg, used.clone()));
            next_id += 1;
        }
    };
    // The live utterance's id: taken at its start, kept until its end.
    let mut live_id = None;
    let mut send_live = |audio: Vec<LiveAudio>, used: &Raised, out: &Sender<Cut>, next: &mut u64| {
        for a in audio {
            let id = *live_id.get_or_insert_with(|| {
                *next += 1;
                *next - 1
            });
            if matches!(a, LiveAudio::End(_) | LiveAudio::Drop) {
                live_id = None;
            }
            let _ = out.send(Cut::Live(id, a, used.clone()));
        }
    };
    let mut live_next = 0u64;
    let mut send_all = |segmenter: &mut Box<dyn Segmenting>, feed: Feed<'_>, used: &Raised, out: &Sender<Cut>| match (live, feed) {
        (false, Feed::Audio(s)) => send_segments(segmenter.accept(s), used, out),
        (false, Feed::Cut) => send_segments(segmenter.cut(), used, out),
        (false, Feed::End) => send_segments(segmenter.flush(), used, out),
        (true, Feed::Audio(s)) => send_live(segmenter.accept_live(s), used, out, &mut live_next),
        (true, Feed::Cut) => send_live(segmenter.cut_live(), used, out, &mut live_next),
        (true, Feed::End) => send_live(segmenter.flush_live(), used, out, &mut live_next),
    };
    let mut dirty = false;
    for msg in &input {
        match msg {
            Input::Audio(mut samples) => {
                dirty = true;
                used = Raised { by: gain.apply(&mut samples), gain: gain.clone() };
                send_all(&mut segmenter, Feed::Audio(&samples), &used, &out);
            }
            Input::EndSession => {
                dirty = false;
                send_all(&mut segmenter, Feed::End, &used, &out);
                let _ = out.send(Cut::EndSession);
            }
            Input::Awake(asleep @ (Awake::Sleep | Awake::Suspend)) => {
                // Going to sleep ends what is being said now, so it is
                // heard, ended and typed while still awake, as a stop
                // would; the microphone, and the session, go on.
                send_all(&mut segmenter, Feed::Cut, &used, &out);
                let _ = out.send(Cut::Awake(asleep));
            }
            Input::NewPassage => {
                let _ = out.send(Cut::NewPassage);
            }
            Input::Reconfigure(config) => {
                gain.set(&config.microphone, config.input_gain, config.auto_gain);
                // Turning voice wake on starts it asleep: a sleep, as above.
                // Turning it off lets everything through from here: what is
                // being said, asleep, isn't to be, and awake it ends as for a
                // sleep.
                if config.voice_wake != voice_wake {
                    send_all(&mut segmenter, Feed::Cut, &used, &out);
                }
                voice_wake = config.voice_wake;
                let _ = out.send(Cut::Reconfigure(config));
            }
            Input::Awake(Awake::Wake) => {
                // What was said before it was woken was said asleep, and is
                // never typed: it ends here, to be dropped by the gate, and
                // what is said from here on is heard on its own.
                send_all(&mut segmenter, Feed::Cut, &used, &out);
                let _ = out.send(Cut::Awake(Awake::Wake));
            }
            Input::Awake(Awake::Resume) => {
                // Not cut: suspending it did, and what came since the
                // microphone did is to be typed if it was awake.
                let _ = out.send(Cut::Awake(Awake::Resume));
            }
            Input::Testing(testing) => {
                // What's said on either side isn't one utterance: one part
                // is typed, the other not.
                send_all(&mut segmenter, Feed::Cut, &used, &out);
                let _ = out.send(Cut::Testing(testing));
            }
            Input::Pad(action) => {
                let _ = out.send(Cut::Pad(action));
            }
        }
    }
    if dirty {
        send_all(&mut segmenter, Feed::End, &used, &out);
        let _ = out.send(Cut::EndSession);
    }
}
