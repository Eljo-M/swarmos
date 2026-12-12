# Compare two text copies with VS Code

The comparison works without an editor. Review a case-sensitive Find/Replace in an explicitly selected UTF-8 file. The edit must match once. Saving both copies creates `Before.txt` and `Proposed.txt` in a fresh local workspace. The source file stays in place. Plain text avoids treating a selected script or project as executable content.

## Windows package

Keep the SwarmOS application package together. The comparison itself requires `SwarmOS.exe`, the matching `WebView2Loader.dll` when the build uses a dynamic loader, and the Windows WebView2 runtime. The separate Windows actions feature uses the matching hash-pinned `runtime/SwarmActions.exe`. Keep the application's existing runtime libraries and notices for other features. Comparing text requires no GGUF, Ollama service or account.

Do not include Microsoft editor files, the editor ZIP, local profiles, lab binaries, generated private keys or prior review folders in a public SwarmOS package.

## Optional editor

A conventional local Visual Studio Code installation can be used after verification. The app checks a fixed location, the Windows trust provider, Microsoft signer and root organization, product name and executable digest. It rejects a portable `data` folder because [Microsoft documents that it overrides profile arguments](https://code.visualstudio.com/docs/setup/portable). These installed-app checks authenticate the executable. They do not independently verify all scripts and resources of an installed copy.

When there is no conventional installation, a user can separately obtain the [Microsoft Windows x64 stable ZIP for 1.150.0](https://update.code.visualstudio.com/1.150.0/win32-x64-archive/stable). Use it in accordance with [Microsoft's terms](https://code.visualstudio.com/license). This is optional and SwarmOS never downloads or installs it. To use this version, check the archive and follow [Microsoft's Windows archive guidance](https://code.visualstudio.com/docs/setup/windows).

1. Check the ZIP SHA-256 against `8c9d11299e55e46248c344542a9aa0b4943297ff06665fed4c3033b1c6e30f01`.
2. Create a fresh directory beside `SwarmOS.exe` named `tools/Microsoft VS Code/1.150.0`. Extract the full ZIP contents there, keeping names, empty directories and hierarchy. Do not put the ZIP itself in that directory. The executable must be `tools/Microsoft VS Code/1.150.0/Code.exe`. Keep the versioned resources directory beside it.
3. Leave this directory unmodified. The current release contains 4,044 entries, including directories, and 1,007,254,493 uncompressed file bytes. The adapter checks the full approved tree before preparing and again before opening. The first scan can take time. A missing, extra or changed entry, an unsafe link or a changed signer blocks the comparison launch. Use local copies if verification fails.

Opening the comparison requires a separate approval. It can take focus. The app invokes the checked executable directly with [VS Code's diff and profile arguments](https://code.visualstudio.com/docs/configure/command-line). It uses new user data, extensions and temporary folders, requests disabled extensions and updates, and sets [telemetry off](https://code.visualstudio.com/docs/configure/telemetry). The editor is an independent application with the user's Windows permissions. These settings cannot guarantee [zero network traffic](https://code.visualstudio.com/docs/supporting/faq). Use only material appropriate to share with that application.

A launch request does not prove a visible window, user review, or save. Save the right-hand `Proposed.txt` in the editor and explicitly request readback in the same SwarmOS session. Only the on-disk working copy is read. The return check validates the original, before-copy and prior signed records. It creates a new `Reviewed.txt` in a different run folder, verifies the bytes and links the new receipt to the prior anchor. A changed digest does not identify the author. No source file is replaced. The local comparison workspace may retain editor state or backups. Keep the entire workspace private.

## Updating the optional archive pin

Release maintainers should obtain a fresh stable Windows x64 release from Microsoft, independently confirm the digest in the [official release metadata](https://update.code.visualstudio.com/api/update/win32-x64-archive/stable/0000000000000000000000000000000000000000), and validate the extracted image with Windows Authenticode. Confirm the product, Microsoft certificate chain, flag support and resource layout before changing a pin. The archive accepted here is from commit `c1c08d4bc39acf595a956a93846b9cd257d466af`.

Run `python desktop/tests/code_diff_archive.py <zip-path>` with Python 3.11 or later to recompute the inventory offline. Its SHA-256 covers relative paths, entry types, lengths and individual SHA-256 values. It does not extract or start any file. The executable SHA-256 is `5e7b5ef5514e5cbfe6011e374bc897f5f9afa7a6f4f05fadad9fc74036fc07f1`, and the approved tree SHA-256 is `44cb9aec86f9e55b5f4a45399ae07d8c6ebf810cb62c9586b2faa854b8bf5b1a`.

Review and update the constants, bounds and independent verification script together in source control. Recheck a fresh positive case and rejection of extra files, substitutions, links, portable profile overrides, non-Microsoft signatures, changed input and expired approvals. Verify the two-copy fallback on Windows without an editor. The app contains only the published archive commitment and the independently derived tree and image pins. It validates the extracted tree locally, so the ZIP need not stay on disk.
