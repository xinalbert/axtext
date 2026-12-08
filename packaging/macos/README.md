# macOS packaging and versions

From the repository root, build a locally signed `.app` with Rust and Python 3.

```sh
sh packaging/macos/build-app.sh
```

The default output is `dist/axtext.app`. Pass another `.app` path to change the
destination. For a prebuilt macOS executable from the same package version, set
`AXTEXT_BINARY_PATH` to its path. Run `sh packaging/macos/sign-app.sh dist/axtext.app`
to sign and verify the bundle after changing its contents.

## Release versions

Use an annotated Git tag in `YYYY-MM-DD` format for the first release of a day
and append `-N` for later revisions on the same day. Choose the next unused
revision across local and remote tags before preparing a release. Keep published
tags fixed.

| Git tag | Cargo and `axtext --version` | macOS display version | macOS build |
| --- | --- | --- | --- |
| `2026-12-08` | `2026.12.8` | `2026.12.8` | `20261208` |
| `2026-12-08-1` | `2026.12.8+1` | `2026.12.8` | `20261208.1` |

Synchronize the manifest, lockfile, and bundle metadata, then verify the exact
release tag before tagging the metadata commit.

```sh
python3 scripts/release_version.py sync --tag 2026-12-08
python3 scripts/release_version.py verify --tag 2026-12-08
```

The build script verifies these three files against the version in the Cargo
manifest before packaging.
