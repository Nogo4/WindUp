# Contributing to WindUp

Contributions are welcome. To propose a change, open a pull request.

## Commits

Commits must follow [Conventional Commits](https://www.conventionalcommits.org):

```text
feat(bar): add a dot indicator
fix(render): draw each layer at the scale of its monitor
docs(config): explain gradients
```

- Make one commit per logical change, with the module it touches as the scope.
- Explain why in the body when it is not obvious.
- Do not list an AI as a co-author: no `Co-Authored-By` line for an AI tool.

## Tests

Code must come with tests. Unit tests go in the file they cover, in a `#[cfg(test)]` module.

Before you open a pull request, run:

```powershell
cargo fmt
cargo clippy --all-targets
cargo test
```

If you add or change a config key, update the [configuration guide](docs/configuration.md) too.

## Pull requests

Describe what changes and why. Images, videos and diagrams are welcome and encouraged: a
screenshot or a short recording is often the best way to show a visual change, and a diagram
helps to explain how something works.

Check that your captures do not show anything private, such as notifications or window titles.
