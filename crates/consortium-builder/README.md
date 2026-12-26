# consortium-builder

Build and stage Linux applications, controller firmware and optional TEE and HMI artifacts.

Use `csti` for normal builds. For an embedded build driver choose the
operation that matches the artifacts you need.

| Function       | Result                                                                        |
| -------------- | ----------------------------------------------------------------------------- |
| `run_fetch`    | Cached dependencies, targets and frontend packages for offline use            |
| `run_generate` | Generated modules, linker maps and endpoint metadata without compiling        |
| `run_check`    | Generated endpoint modules and type checks without linking or staging         |
| `run_pipeline` | Linked binaries, remoteproc firmware, configuration and local deployment tree |

For endpoint build scripts, disable default features and enable only
`build-script`. Call `consortium_builder::build_script::configure()` to
use prepared output or run the installed `csti generate` automatically.

Supply a Linux kernel checkout for device tree integration. TAs need an
OP-TEE development kit. Keep the per-endpoint `target/` directories intact
so the builder can find firmware ELFs. Review the generated `dist/README.md`
before deploying.

[API reference](https://docs.rs/consortium-builder) · [Guide](https://book.csti.dev/content/guide/build-and-deploy.html)

License: Apache-2.0
