//! How far a message with files got, and stopping it.

use rune::{El, Tx, row};
use rune_kit::{Button, ButtonVariant, Kit, Progress};

use super::{Compose, FIELD, Phase, Refusal, status};
use crate::app::State;

impl State {
    /// Puts the message on its way back in the field, or holds it if something is in the way.
    pub(super) fn cancel_sending(&mut self, tx: &mut Tx) {
        let Some(compose) = self.compose() else {
            return;
        };
        if !compose.sending.as_ref().is_some_and(|t| t.cancel()) {
            return;
        }
        compose.sending = None;
        compose.first = Phase::Failed(Refusal::Cancelled);
        self.take_back(tx);
        tx.focus(FIELD, false);
    }
}

pub(super) fn view(compose: &Compose, k: &Kit) -> El {
    let has_files = compose
        .queue
        .front()
        .is_some_and(|out| !out.draft.files.is_empty());
    let percent = compose.sending.as_ref().and_then(|t| t.percent());
    if !has_files {
        return status("Enviando…", k);
    }
    if percent == Some(100) {
        return status("Terminando de enviar…", k);
    }
    let percent = percent.unwrap_or(0);
    row()
        .w_full()
        .max_w(400.0)
        .gap(12.0)
        .items_center()
        .child(
            row().grow(1.0).min_w(0.0).child(
                Progress::new(Some(f32::from(percent) / 100.0))
                    .label("Enviando…")
                    .show_value()
                    .build(k)
                    .key("progress"),
            ),
        )
        .child(
            Button::new("Cancelar")
                .variant(ButtonVariant::Ghost)
                .on_press(|s: &mut State, tx: &mut Tx| s.cancel_sending(tx))
                .build(k)
                .label("Cancelar o envio")
                .key("cancel-sending"),
        )
}
