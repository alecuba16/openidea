# Panel audit (mechanical, run on the merged tip)

- 39 panels, 12,301 lines.
- Commands called: 102 distinct names across all panels. All 102 are registered by `#[command]`
  in `crates/ide-host/src/ops/**` or by the web dispatcher; two apparent misses were my regex
  (`docker_compose_op` has a multi-line signature) and a type literal (`"incoming"`), not defects.
- Zero hex colour literals in panel code.
- Subscriptions: 24 panels subscribe with `onEvent`. Every one tears down: either
  `effect(() => onEvent(...))`, or `const off = onEvent(...)` returned from the effect, or
  `cleanup(onEvent(...))`. Checked by three patterns plus one runtime test: switching panels six
  times left the Git panel's rendered text identical (1085 chars before and after), so handlers
  do not accumulate.
- No `setInterval` anywhere in panel code.
