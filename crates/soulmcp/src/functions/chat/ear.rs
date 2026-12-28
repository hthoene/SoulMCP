//! Listens to the chat, but only while there is a key that may read it.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, MutexGuard, PoisonError};

use soulkit_server::sdk::event::{PlayerChat, PlayerCommand};
use soulkit_server::sdk::slots::Permission;
use soulkit_server::sdk::{Load, Mode, Player, Priority, Result, Subscription};
use soulmcp_core::Core;
use soulmcp_core::chat::{Chat, Said, Typed, is_public, typed};
use soulmcp_core::gate::now;

use super::super::happening;
use super::super::tick::failed;

static CHAT: Mutex<Chat> = Mutex::new(Chat::new());
static HANDLERS: Mutex<Vec<Subscription>> = Mutex::new(Vec::new());
/// Whether a key may read private messages, too.
static HEARS_PRIVATE: AtomicBool = AtomicBool::new(false);
/// Whether a key may take messages back.
static DELETES: AtomicBool = AtomicBool::new(false);

/// What was said and is still kept.
pub fn chat() -> MutexGuard<'static, Chat> {
    CHAT.lock().unwrap_or_else(PoisonError::into_inner)
}

fn handlers() -> MutexGuard<'static, Vec<Subscription>> {
    HANDLERS.lock().unwrap_or_else(PoisonError::into_inner)
}

fn keep(player: Player, name: String, to: Option<String>, text: &str, signature: &[u8]) {
    if to.is_some() && !HEARS_PRIVATE.load(Ordering::Acquire) {
        return;
    }
    let said = Said {
        at: now(),
        by: name,
        player: Some(player.uuid().to_u128()),
        to,
        text: text.to_owned(),
        signature: (!signature.is_empty() && DELETES.load(Ordering::Acquire))
            .then(|| signature.into()),
    };
    happening::said(&said);
    chat().keep(said);
}

/// Is ready to listen. In `load`; until [`follow`] wants it the server does not even make these
/// events.
pub fn listen<P: Send + 'static, M: Mode<P>>(load: &mut Load<P, M>) -> Result<()> {
    // Last of all, since a plugin can still cancel a message or say who reads it.
    let on = load.on::<PlayerChat>().priority(Priority::MONITOR);
    let chat = on.ignore_cancelled().rested().handle(|_, _, event| {
        let readers = event.receives();
        let all = readers.len();
        let reading = readers.iter().filter(|reads| **reads != 0).count();
        let to = (!is_public(reading, all)).then(|| "some players".to_owned());
        keep(
            Player::new(event.player()),
            event.name().to_owned(),
            to,
            event.text(),
            event.signature(),
        );
        Ok(())
    })?;
    let on = load.on::<PlayerCommand>().priority(Priority::MONITOR);
    let commands = on.ignore_cancelled().rested().handle(|_, _, event| {
        let player = Player::new(event.player());
        let (to, text) = match typed(event.text()) {
            Some(Typed::Everybody(command, text)) => {
                let node = format!("minecraft.command.{command}");
                let may = match player.permission_state(&node)? {
                    Permission::Allow => true,
                    Permission::Deny => false,
                    // Nobody has settled it. In the game all may use `/me`, and only operators `/say`.
                    _ => command == "me" || player.has_permission(&node)?,
                };
                if !may {
                    return Ok(());
                }
                (None, text)
            }
            Some(Typed::Private(to, text)) => (Some(to), text),
            None => return Ok(()),
        };
        keep(player, event.name().to_owned(), to, text, &[]);
        Ok(())
    })?;
    *handlers() = vec![chat, commands];
    Ok(())
}

/// Listens or rests, whatever fits the keys now, and forgets what nobody may read any more.
pub fn follow(core: &Core, is_over: bool) {
    let views = if is_over {
        Vec::new()
    } else {
        core.active_views(now())
    };
    let reading = views.iter().filter(|view| view.find("chat_read").is_some());
    let reading: Vec<_> = reading.collect();
    let deletes = reading
        .iter()
        .any(|view| view.find("chat_delete").is_some());
    let private = reading.iter().map(|view| view.rights.sees_private());
    let private: Vec<_> = private.collect();
    let (is_wanted, hears_private) = (!private.is_empty(), private.contains(&true));
    let most = core.settings.get().private.chat_lines;
    let mut chat = chat();
    if HEARS_PRIVATE.swap(hears_private, Ordering::AcqRel) && !hears_private {
        chat.forget_private();
    }
    if DELETES.swap(deletes, Ordering::AcqRel) && !deletes {
        chat.forget_signatures();
    }
    let is_listening = chat.since().is_some();
    if is_wanted {
        chat.begin(now(), most);
    } else if is_listening {
        chat.rest();
    }
    drop(chat);
    if is_wanted != is_listening {
        for handler in handlers().iter() {
            if let Err(error) = handler.set_armed(is_wanted) {
                let failed = failed(error);
                soulkit_server::sdk::warn!("the chat cannot be followed: {failed:?}");
            }
        }
    }
}
