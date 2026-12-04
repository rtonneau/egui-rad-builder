# Ticket 01: show-generated-code

**Model:** fast
**Effort:** low

**Acceptance Criteria:**
- [ ] Clicking Generate Code (toolbar and menu), pressing Ctrl+G, or running Export JSON fills the output and switches the right panel to the Code tab.
- [ ] One helper sets `generated` and the tab, and every path uses it.
- [ ] A headless app test clicks Generate Code and asserts the Code tab shows generated text.

**Files to Touch:**
- `src/app.rs`

**Verification Step:**

Run:
```bash
cargo test --lib app::
```

Expected:
All app tests pass, including the new Generate Code test.

**Notes:**

Paths: `app.rs:1172` (button), `1181` (Export JSON), `1443` (menu), `1927` (Ctrl+G). Auto-generate (line 1969) must NOT switch the tab every frame.
