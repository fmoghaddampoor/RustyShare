//! Native file dialogs opened without blocking or re-entering the GPUI event loop.
//!
//! A synchronous `rfd` dialog pumps window messages. Inside a click handler the GPUI `App` is
//! already borrowed, so any app wake-up delivered by that nested pump would panic. The dialogs
//! therefore run on their own thread and hand the choice back to the event loop.

use gpui::App;
use rfd::FileDialog;
use std::sync::atomic::{AtomicBool, Ordering};

static DIALOG_OPEN: AtomicBool = AtomicBool::new(false);

struct OpenDialogGuard;

impl Drop for OpenDialogGuard {
    fn drop(&mut self) {
        DIALOG_OPEN.store(false, Ordering::Release);
    }
}

/// Shows `dialog` on a separate thread and passes the choice to `on_chosen` there.
///
/// Does nothing while another dialog is open, or when the user cancels.
pub fn choose_on_thread<Choice: 'static>(
    dialog: FileDialog,
    show: impl FnOnce(FileDialog) -> Option<Choice> + Send + 'static,
    on_chosen: impl FnOnce(Choice) + Send + 'static,
) {
    if DIALOG_OPEN.swap(true, Ordering::AcqRel) {
        return;
    }
    let spawned = std::thread::Builder::new()
        .name("rustyshare-file-dialog".into())
        .spawn(move || {
            let choice = {
                let _guard = OpenDialogGuard;
                show(dialog)
            };
            if let Some(choice) = choice {
                on_chosen(choice);
            }
        });
    if let Err(err) = spawned {
        DIALOG_OPEN.store(false, Ordering::Release);
        log::error!("Could not open the file dialog: {err}");
    }
}

/// Shows `dialog` and runs `on_chosen` on the UI thread once the user has chosen.
pub fn choose<Choice: Send + 'static>(
    cx: &mut App,
    dialog: FileDialog,
    show: impl FnOnce(FileDialog) -> Option<Choice> + Send + 'static,
    on_chosen: impl FnOnce(Choice, &mut App) + 'static,
) {
    let (choice_tx, choice_rx) = async_channel::bounded(1);
    choose_on_thread(dialog, show, move |choice| {
        let _ = choice_tx.send_blocking(choice);
    });
    cx.spawn(async move |cx| {
        if let Ok(choice) = choice_rx.recv().await {
            cx.update(|cx| on_chosen(choice, cx));
        }
    })
    .detach();
}
