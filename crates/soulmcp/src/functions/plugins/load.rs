use std::fmt::Write as _;

use soulkit_api::record;
use soulkit_api::tools::Tool;
use soulkit_server::sdk::plugins::{self, ChangeResult, PluginState};
use soulmcp_core::files::package::{Form, Package, look, sum_of};
use soulmcp_core::files::place::is_name;
use soulmcp_core::files::{Dir, Kind};
use soulmcp_core::gate::Call;
use soulmcp_core::hide;
use soulmcp_core::told::{Question, Stop};

use super::super::worlds::extra::server;
use super::super::{Own, Reply};
use super::known::{change, form, known, named, note};

record! {
    /// Which file.
    pub struct Input {
        /// The name of the file in the folder `plugins`, such as `Shop.jar`.
        file: String,
    }
}

record! {
    /// What was loaded.
    pub struct Answer {
        /// The name of the plugin.
        plugin: String,
        /// Its version.
        version: String,
        /// `running`, or `after-restart` if it runs only from the next start of the server on.
        state: String,
        /// What the server says about it.
        note: Option<String>,
    }
}

pub struct Load;

fn plan(input: &Input) -> Result<(Package, Question), Stop> {
    let file = &input.file;
    let shown = named(file);
    if !is_name(file) || Form::of(file) != Some(Form::Java) {
        return Err(Stop::Refused(format!(
            "{shown} is no name of a .jar in the folder plugins. Only plugins for Paper and Spigot are \
             loaded while the server runs; others run from the next restart on."
        )));
    }
    let no_plugin = |why: String| Stop::Refused(format!("plugins/{shown}: {why}."));
    let folder = Dir::open(&server()?.join(Form::Java.folder()));
    let opened = folder.and_then(|folder| folder.file(file));
    let (mut content, about) = opened.map_err(|error| no_plugin(error.to_string()))?;
    if !matches!(about.kind, Kind::File) {
        return Err(no_plugin("this is no file".to_owned()));
    }
    let package = look(&mut content, Form::Java).map_err(|why| no_plugin(why.why()))?;
    let known = known()?;
    let mut known = known.iter().flatten();
    let runs = known.any(|one| {
        form(one) == Form::Java && one.id == package.id && one.state == PluginState::Running
    });
    if runs {
        return Err(Stop::Refused(format!(
            "{} runs already. A new version of it counts from the next restart on.",
            named(&package.id)
        )));
    }
    let sum = sum_of(&mut content).map_err(|why| no_plugin(why.why()))?;
    let text = format!(
        "Load the plugin {} from plugins/{shown} and switch it on. A plugin is a program: it can do \
         everything on this server.",
        named(&package.id)
    );
    let mut words = format!("version {}", hide::line(&package.version, 40));
    if !package.needs.is_empty() {
        let _ = write!(words, "; needs {}", package.needs.join(", "));
    }
    let question = Question::from(text).with_words_of_plugin(&words);
    Ok((package, question.with_facts([format!("sha256 {sum}")])))
}

impl Own for Load {
    type Input = Input;
    type Output = Answer;

    fn tool() -> Tool {
        let text = "Loads a new plugin for Paper or Spigot whose .jar is in the folder plugins already, \
            such as after plugins.install, without a restart. All others, and new versions of plugins \
            that run, count from the next restart on. A person has to agree.";
        Tool::danger("plugins.load", text)
            .title("Load a new plugin")
            .long()
    }

    fn check(_: &Call<'_>, input: &Input) -> Result<Option<Question>, Stop> {
        Ok(Some(plan(input)?.1))
    }

    fn run(call: &Call<'_>, input: Input) -> Result<Reply<Answer>, Stop> {
        let (package, question) = plan(&input)?;
        call.still_fits(&question)?;
        let end = change(call, "it is loaded", |done| {
            plugins::load(&input.file, move |_, end| {
                done(end);
                Ok(())
            })
        })?;
        let state = match end.result {
            ChangeResult::NextStart => "after-restart",
            _ => "running",
        };
        let answer = Answer {
            plugin: named(&package.id),
            version: hide::line(&package.version, 60),
            state: state.to_owned(),
            note: note(call, &end),
        };
        Ok(answer.into())
    }
}
