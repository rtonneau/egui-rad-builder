# Ticket 01: show-generated-code

**Status:** ✅ Done

## Local Test Result

`cargo test --lib app::` → `test result: ok. 30 passed; 0 failed` (includes the new `generate_code_shows_the_code_tab_with_the_generated_code`). Output: `.scratch/tests/2026-12-04__canvas-ux/01-test.txt`.

## Review Notes

Inline, base e6188cbbead4249fc1bc92f61d64c42f36ee28b3; the only pre-existing changes were the gps session files. One helper, `show_generated`, sets `generated` and `right_panel_tab = 1`. The toolbar button, the File menu Generate Code, Export JSON and Ctrl+G use it. Auto-generate still only sets `generated`, so it doesn't switch the tab every frame. The headless test clicks the toolbar button and checks that the tab is shown, the code holds `fn main`, and "Generated Output" is painted.

## Blockers / Challenges

None

## Commits

- 3764919 fix: Generate Code and Export JSON show the Code tab (ticket 01)

## Time Spent

2m (ticket-start.js to ticket-complete.js)
