# Changelog

Versions follow [SemVer](https://semver.org); below 1.0 a breaking change raises the middle number.

## Unreleased

- Keys for agents with levels, rights, worlds and limits, kept as hashes in `plugins/soulmcp/keys.toml`.
- Other plugins offer functions to agents with the agreement `<plugin>:tools`; SoulMCP finds them whichever starts first and is loaded anew. `functions.new` and `/soulmcp allow-plugin` say whether they count. `examples/shop` is such a plugin, native, as WASM and in Java.
- `/soulmcp`: keys, rights and why a key may use a function or not.
