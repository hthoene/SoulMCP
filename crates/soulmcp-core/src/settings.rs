//! The settings of the plugin, `config.toml`.

use std::collections::BTreeMap;

use soulkit::config::{Choice, List, Named, Rule, Switch, Table, Text, Value, Whole};
use soulkit::message::Message;
use soulkit::{color_settings, message_settings, settings};
use soulkit_api::tools::Class;

use crate::key::Confirm;

/// The word of a [`Class`].
#[derive(Debug)]
struct ClassWord;

impl Rule for ClassWord {
    type Value = Class;

    fn read(&self, value: &Value<'_>) -> Result<Class, Message> {
        Ok(Class::from(CLASSES.read(value)?))
    }

    fn write(&self, class: &Class) -> String {
        format!("{:?}", class.word())
    }
}

const CLASSES: Choice<&str> =
    Choice(&[("read", "read"), ("change", "change"), ("danger", "danger")]);

/// What happens to the functions of a plugin nobody has decided about.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NewPlugins {
    /// They count at once.
    Count,
    /// They wait until somebody allows the plugin.
    Wait,
}

/// The words for [`Confirm`].
pub const CONFIRMS: &[(&str, Confirm)] = &[
    ("danger", Confirm::Danger),
    ("all", Confirm::All),
    ("after-foreign-text", Confirm::AfterForeignText),
    ("never", Confirm::Never),
];

settings! {
    /// The connection is encrypted with a certificate of yours, for agents on other machines. Both
    /// are files in PEM, by their full path or from the folder of this file, and are read again
    /// when they change. Empty: nothing is encrypted. docs/remote.md in the repository has the
    /// other ways, which are often simpler.
    pub struct Encryption {
        /// The certificate, followed by its chain, such as fullchain.pem of certbot. The programs of
        /// the agents have to trust it, and have to connect to a name that is in it.
        certificate: String = String::new() => Text,
        /// The private key without a password, such as privkey.pem of certbot. The user the server
        /// runs as has to be able to read it, and nobody else should.
        key: String = String::new() => Text,
        /// New connections a second from one address (IPv6: a /56), since each costs the processor
        /// about a millisecond. Addresses from which an agent has come in before, this machine and
        /// trusted-proxies have no limit. 0 means no limit.
        handshakes_a_second: u32 = 20 => Whole(0, 10_000),
    }
}

impl Encryption {
    /// Whether anything of it is set.
    pub const fn is_wanted(&self) -> bool {
        !self.certificate.is_empty() || !self.key.is_empty()
    }
}

settings! {
    /// Where SoulMCP listens. Without a key it does not listen at all.
    pub struct Listen {
        /// The address. Only programs on this machine reach 127.0.0.1. From another machine an SSH
        /// tunnel is the simplest way: ssh -L 25590:127.0.0.1:25590 you@server
        /// In a container it has to be 0.0.0.0, with allow-plain or a certificate, and -p 127.0.0.1:25590:25590.
        address: String = "127.0.0.1".to_owned() => Text,
        /// The port. Not that of the game.
        port: u16 = 25590 => Whole(1, 65535),
        /// Whether to listen on an address other machines reach although nothing is encrypted
        /// then: whoever is on the way can read the keys. Right behind a proxy that encrypts, in
        /// a private network such as WireGuard, and in a container. With a certificate in
        /// listen.tls it is not needed.
        allow_plain: bool = false => Switch,
        /// Web pages that may call SoulMCP, such as "https://example.com". All others are refused.
        origins: Vec<String> = Vec::new() => List(Text, 100),
        /// Addresses of proxies in front of SoulMCP, ["127.0.0.1"] for one on this machine. Only
        /// from them the header X-Forwarded-For says who an agent is, and they have to send it.
        trusted_proxies: Vec<String> = Vec::new() => List(Text, 100),
        /// Connections at the same time. One of eight is kept for addresses from which an agent has
        /// come in before, and one key never takes more than three of four.
        connections: usize = 32 => Whole(1, 256),
        /// Connections from one address (IPv6: a /64) that have not shown a key yet; from a /56 twice
        /// as many. One more cuts the oldest of them, as it does when no place is left at all: an
        /// agent shows its key at once. This machine and trusted-proxies stand for many and have only
        /// the limit of all places.
        strangers: usize = 8 => Whole(1, 256),
        tls: Encryption,
    }
}

settings! {
    /// Functions for agents.
    pub struct Functions {
        /// Functions that no key gets, whatever its rights: ["players.list", "shop.*"].
        off: Vec<String> = Vec::new() => List(Text, 1000),
        /// Whether functions of a plugin that is not in the list below count at once ("all"), or
        /// wait for /soulmcp allow-plugin ("ask"). A key needs the right for them in any case.
        new: NewPlugins = NewPlugins::Count => Choice(&[
            ("all", NewPlugins::Count),
            ("ask", NewPlugins::Wait),
        ]),
        /// Plugins whose functions count or not: { shop = true, casino = false }.
        /// /soulmcp allow-plugin changes this.
        plugins: BTreeMap<String, bool> = BTreeMap::new() => Table(Switch, 1000),
        /// Other classes than the functions give themselves: { "shop.price" = "read" }.
        /// read changes nothing, change can be undone, danger asks a person first.
        class: BTreeMap<String, Class> = BTreeMap::new() => Table(ClassWord, 1000),
        /// Whether agents may call what plugins offer each other, not agents: plugins.api-list and
        /// plugins.api-call, which only the level full has. SoulMCP cannot tell what such a function does,
        /// so a person is asked each time.
        interfaces: bool = false => Switch,
        /// From so many functions on that a key may use, every agent gets the short list and
        /// searches for the others, also Claude Code, which otherwise gets all: it reads the
        /// descriptions only when it needs them, but the names always, and those of 500 functions
        /// are as long as the whole short list. An agent that is connected keeps what it has
        /// until there are twice as many. 0 means never. /soulmcp key view decides for one key.
        short_from: usize = 500 => Whole(0, 100_000),
    }
}

settings! {
    /// A set of rights keys can start with.
    pub struct LevelSettings {
        /// The level it builds on: none, look, moderate, build, operate, full, or one of yours.
        based_on: String = "none".to_owned() => Text,
        /// What it allows and denies besides: ["players.*", "-players.kick"]. The more exact entry
        /// decides, and of two equally exact ones the one that denies.
        rights: Vec<String> = Vec::new() => List(Text, 1000),
    }
}

settings! {
    /// Questions to a person before an agent does something.
    pub struct Confirming {
        /// What new keys ask for: "danger", "all" (changes too), "after-foreign-text" (changes too,
        /// for half an hour after the agent has read text of strangers).
        /// Only the console can switch the questions off, for a single key: /soulmcp key unlock.
        default: Confirm = Confirm::Danger => Choice(&[
            ("danger", Confirm::Danger),
            ("all", Confirm::All),
            ("after-foreign-text", Confirm::AfterForeignText),
        ]),
        /// Commands about which a person is always asked, also where a key may run them by name:
        /// "op" for all lines that begin so, "whitelist off" only for these. Free commands and
        /// those that run others always ask.
        commands: Vec<String> = [
            "ban-ip", "deop", "op", "pardon-ip", "reload", "restart", "save-off", "soulshale", "stop",
            "whitelist off",
        ].map(str::to_owned).to_vec() => List(Text, 1000),
        /// Minutes until a question without an answer means no.
        wait_minutes: u32 = 10 => Whole(1, 1440),
        /// Minutes for which "always" agrees to the same function for the same key.
        always_minutes: u32 = 60 => Whole(1, 1440),
        /// Players an agent may kick, ban, let in, move or put on the whitelist without a question,
        /// in one call or in several within players-minutes. 0 asks for each.
        players: u32 = 5 => Whole(0, 1000),
        /// Minutes for which these players are counted.
        players_minutes: u32 = 10 => Whole(1, 1440),
    }
}

settings! {
    /// Commands of the server and its plugins that agents run with command.run, always under the name of
    /// the key and never as the console. A key needs the right soulmcp.command.<name> for each.
    pub struct Commands {
        /// Whether the right soulmcp.command.* counts, with which a key runs any command, also those that
        /// run others. Such a key can do everything here in the end, and a person is asked each time.
        free: bool = false => Switch,
        /// Commands that run others, so that their name does not tell what happens. A key may run
        /// them only while free is on.
        nested: Vec<String> = [
            "debug", "execute", "function", "return", "schedule", "sudo", "test",
        ].map(str::to_owned).to_vec() => List(Text, 1000),
    }
}

settings! {
    /// Limits for each key that has none of its own (/soulmcp key limit). 0 means no limit.
    /// /soulmcp key unlock lifts those of a single key, except the ones for the ticks and wrong keys.
    pub struct Limits {
        /// Calls a minute.
        calls_a_minute: u32 = 120 => Whole(0, 100_000),
        /// Calls right after each other before that counts.
        calls_in_a_row: u32 = 20 => Whole(1, 10_000),
        /// Calls at the same time.
        calls_at_once: u32 = 4 => Whole(0, 64),
        /// Other requests a minute, which call nothing: the list of functions, the search in it, the start
        /// of a connection. The same for all keys.
        requests_a_minute: u32 = 60 => Whole(0, 100_000),
        /// Jobs that run at the same time: work that takes long, such as a backup.
        jobs_at_once: u32 = 4 => Whole(0, 64),
        /// Pictures a minute.
        pictures_a_minute: u32 = 20 => Whole(0, 1000),
        /// Questions to people that wait for an answer.
        questions: u32 = 5 => Whole(0, 64),
        /// New questions to people a minute, so that nobody has to read one after the other from an
        /// agent that takes each of them back.
        questions_a_minute: u32 = 6 => Whole(0, 1000),
        /// Milliseconds of a tick that all agents together may take on average for looking at worlds.
        tick_ms: u32 = 2 => Whole(0, 50),
        /// Minutes between two backups an agent makes. The server keeps only some of them
        /// (backup.keep in soulshale.toml), and a new one pushes the oldest out.
        backup_minutes: u32 = 10 => Whole(0, 1440),
        /// Megabytes of files a key writes in a day, plugins it installs included.
        files_mb_a_day: u32 = 100 => Whole(0, 1_000_000),
        /// Blocks a single call changes, such as a build. Plugins can have a lower limit of their
        /// own, as SoulEdit has.
        blocks_a_call: u32 = 5_000_000 => Whole(0, 4_000_000_000),
        /// Blocks a key changes within an hour, those of undo and redo included. While a build runs, all
        /// it may change counts. Not kept over a restart of the server.
        blocks_an_hour: u32 = 50_000_000 => Whole(0, 4_000_000_000),
        /// Wrong keys from an address within a minute until it is shut out for 10 minutes. A right
        /// key opens all the same. Addresses of this machine are never shut out; they only get a 429.
        wrong_keys: u32 = 10 => Whole(1, 1000),
    }
}

settings! {
    /// How long answers may be. Agents pay for each word and lose sight of long ones.
    pub struct Answers {
        /// Kilobytes an answer has at most if the agent asks for no other size.
        size_kb: usize = 20 => Whole(1, 1000),
    }
}

settings! {
    /// What agents do is written into log/<day>.jsonl, refused calls too. Of a day with very much there
    /// are several files.
    pub struct Log {
        /// Days it is kept.
        days: u32 = 90 => Whole(1, 3650),
        /// Megabytes all of it takes at most. The oldest file goes first.
        size_mb: u64 = 1000 => Whole(1, 1_000_000),
        /// Megabytes one key writes in a day. After that its lines are short ones for the rest of the
        /// day: the function, what became of it, and only the hash of the input. So no agent pushes
        /// out what the others have done. Never more than a twentieth of size-mb. 0 means no limit;
        /// /soulmcp key limit has one for a single key.
        key_mb_a_day: u32 = 20 => Whole(0, 100_000),
        /// Whether the console shows it as well, for servers that collect their log elsewhere.
        also_console: bool = false => Switch,
    }
}

impl Log {
    /// The bytes a key writes in a day before its lines get short, 0 for any number. What is set for
    /// this key alone counts as it is.
    pub fn share(&self, own: Option<u32>) -> u64 {
        const MB: u64 = 1_000_000;
        let usual = (u64::from(self.key_mb_a_day) * MB).min(self.size_mb * MB / 20);
        own.map_or(usual, |own| u64::from(own) * MB)
    }
}

settings! {
    /// What agents have done is kept so that it can be taken back, with undo.run by the agent or
    /// /soulmcp undo by a person. A deleted world is kept whole, in undo/.
    pub struct Undoing {
        /// Days it is kept.
        days: u32 = 30 => Whole(1, 3650),
        /// Megabytes that deleted worlds and other files take at most. The oldest go first, and the
        /// question to a person names them. What alone is larger is not deleted at all.
        size_mb: u64 = 20_000 => Whole(1, 100_000_000),
        /// Changes without files that are kept, such as the time of a world.
        entries: usize = 1000 => Whole(1, 10_000),
    }
}

settings! {
    /// Files of the server, for keys that may use files.*. Whoever may write files or install plugins
    /// can in the end do everything on this server, since a plugin is a program that runs in it.
    pub struct Files {
        /// Folders outside that of the server which such a key may enter, too, by a name of yours:
        /// { maps = "/srv/maps" }. A key needs the right soulmcp.files.<name>; the level full has all
        /// of them. An agent writes the full path: /srv/maps/list.txt.
        roots: BTreeMap<String, String> = BTreeMap::new() => Table(Text, 100),
    }
}

settings! {
    /// Installing plugins, for keys that may use plugins.install.
    pub struct Installing {
        /// Where plugins may be fetched from: the name of a site, or with the beginning of a path behind
        /// it. Always with https. Such a site may send on to another one, as GitHub does for its
        /// files. From github.com only files of releases are fetched. Empty: from nowhere, only files
        /// that are on the server already.
        sites: Vec<String> = [
            "cdn.modrinth.com", "hangarcdn.papermc.io", "github.com/hthoene",
        ].map(str::to_owned).to_vec() => List(Text, 1000),
        /// Megabytes a plugin has at most.
        size_mb: u64 = 100 => Whole(1, 1000),
    }
}

settings! {
    /// What agents can wait for with events.wait.
    pub struct Happening {
        /// Milliseconds a tick takes on average within five seconds from which on it counts as slow
        /// for server.slow. Above 50 the server falls behind.
        slow_ms: u32 = 50 => Whole(1, 10_000),
    }
}

settings! {
    /// What players say and do. You answer for what leaves the server through an agent.
    pub struct Private {
        /// Lines of the chat that are kept for chat.read, in memory only, and only while there is a
        /// key that may read them. 0 keeps none, and events.wait tells of none.
        chat_lines: usize = 2000 => Whole(0, 2000),
        /// Commands of your plugins whose words log.read may show to every agent: ["home", "warp"].
        /// The harmless commands of the game are known. Of all others only the name is shown, since
        /// what follows can be a message to somebody; soulmcp.see.private shows that, too.
        shown_commands: Vec<String> = Vec::new() => List(Text, 1000),
        /// Commands of your plugins whose words are passwords: ["unlock"]. log.read shows them to no
        /// agent, except with /soulmcp key unlock. Those of the usual plugins are known, such as /login and /register.
        login_commands: Vec<String> = Vec::new() => List(Text, 1000),
    }
}

message_settings! {
    pub struct Messages for "SoulMCP" {}
}

color_settings! {
    /// The colours of messages.
    pub struct Colors {}
}

settings! {
    /// Settings of SoulMCP. /soulmcp reload reads them again.
    ///
    /// An agent reads what players write: in the chat, on signs, in names. A model cannot always
    /// tell such text from an order. Rights, questions and limits bound what can come of it, but
    /// nobody can promise that it never falls for it. Give an agent only what its work needs.
    pub struct Settings {
        listen: Listen,
        functions: Functions,
        /// A section for each level of your own: [levels.helper].
        levels: Named<LevelSettings>,
        confirm: Confirming,
        commands: Commands,
        limits: Limits,
        answers: Answers,
        log: Log,
        events: Happening,
        private: Private,
        undo: Undoing,
        files: Files,
        plugins: Installing,
        messages: Messages,
        colors: Colors,
    }
}

#[cfg(test)]
mod tests {
    use soulkit::testing::check_settings;

    use super::*;

    #[test]
    fn a_small_log_has_small_shares() {
        let log = |size_mb, key_mb_a_day| Log {
            size_mb,
            key_mb_a_day,
            ..Log::default()
        };
        assert_eq!(Log::default().share(None), 20_000_000);
        assert_eq!(log(10, 20).share(None), 500_000);
        assert_eq!((log(10, 0).share(None), log(10, 20).share(Some(0))), (0, 0));
        assert_eq!(log(10, 20).share(Some(7)), 7_000_000);
    }

    #[test]
    fn every_setting_is_described_and_admits_its_default() {
        check_settings::<Settings>();
    }
}
