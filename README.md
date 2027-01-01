# Development

Your new bare-bones project includes minimal organization with a single `main.rs` file and a few assets.

```
project/
├─ assets/ # Any assets that are used by the app should be placed here
├─ src/
│  ├─ main.rs # main.rs is the entry point to your application and currently contains all components for the app
├─ Cargo.toml # The Cargo.toml file defines the dependencies and feature flags for your project
```

### Automatic Tailwind (Dioxus 0.7+)

As of Dioxus 0.7, there no longer is a need to manually install tailwind. Simply `dx serve` and you're good to go!

Automatic tailwind is supported by checking for a file called `tailwind.css` in your app's manifest directory (next to Cargo.toml). To customize the file, use the dioxus.toml:

```toml
[application]
tailwind_input = "my.css"
tailwind_output = "assets/out.css" # also customize the location of the out file!
```

### Tailwind Manual Install

To use tailwind plugins or manually customize tailwind, you can can install the Tailwind CLI and use it directly.

### Tailwind
1. Install npm: https://docs.npmjs.com/downloading-and-installing-node-js-and-npm
2. Install the Tailwind CSS CLI: https://tailwindcss.com/docs/installation/tailwind-cli
3. Run the following command in the root of the project to start the Tailwind CSS compiler:

```bash
npx @tailwindcss/cli -i ./input.css -o ./assets/tailwind.css --watch
```

### Serving Your App

Run the following command in the root of your project to start developing with the default platform:

```bash
dx serve
```

To run for a different platform, use the `--platform platform` flag. E.g.
```bash
dx serve --platform desktop
```


### Synapse UI components

Import the primitives from `synapse::ui`. The app already loads their stylesheet, Tailwind output, design tokens, and motion preferences.

| Use | Components |
| --- | --- |
| Actions | `Button`, `IconButton`, `DropdownMenu` |
| Forms | `InputField`, `SearchInput`, `ToggleSwitch`, `SegmentedControl` |
| Overlays | `Tooltip`, `Dialog`, `ConfirmDialog` |
| Navigation and layout | `Tabs`, `TabPanel`, `ScrollableList`, `ResizablePanels` |
| Feedback and data | `StatusIndicator`, `ProgressIndicator`, `ToastProvider`, `EmptyState`, `Skeleton`, `MetricCard` |

```rust
use dioxus::prelude::*;
use synapse::ui::{show_dialog, Button, ButtonVariant, ConfirmDialog};

#[component]
fn RemoveProjectAction(on_remove: EventHandler<()>) -> Element {
    rsx! {
        Button {
            variant: ButtonVariant::Secondary,
            aria_haspopup: "dialog",
            onclick: move |_| show_dialog("confirm-remove-project"),
            "Remove project"
        }
        ConfirmDialog {
            id: "confirm-remove-project",
            title: "Remove this project?",
            description: "Its project record will be removed from this workspace.",
            confirm_label: "Remove project",
            destructive: true,
            on_confirm: on_remove,
        }
    }
}
```

Use unique document IDs for dialogs, menus, tab groups, and split handles. Use the tooltip's ID for the trigger's `aria-describedby`. Tabs, switches, segmented controls, and split panels use parent-owned values and callbacks. Give a stacked split an explicit container height. Place metric cards inside a `dl`.

Call `use_toasts()` under the app's `ToastProvider` to show feedback. Toasts stay available until dismissed.

### Conversation history

Synapse checks readable Codex, Claude Code, Gemini CLI, and Cursor histories at startup and every two minutes. Use **Sync conversations** in the header or Integrations to check immediately. Conversations and appended messages are saved to the local workspace database. Unchanged sources are skipped, and an unreadable history does not stop the rest.

For ChatGPT or Claude chats stored only in an online account, download the conversation export from the provider and choose **Import export** in Integrations. Select the ZIP or conversation JSON directly.

### Conversation handoff

Save a checkpoint in the source conversation, then open a conversation in the destination tool and load the returned ID.

| Tool | Save this conversation | Load checkpoint 42 |
| --- | --- | --- |
| Codex | `$synapse save Checkout fix` | `$synapse 42` |
| Antigravity | `/synapse save Checkout fix` | `/synapse 42` |
| Claude Code | `/synapse save Checkout fix` | `/synapse 42` |

Invoke the skill without arguments to list recent conversations. You can also load a conversation already imported into Synapse by ID or search phrase. The source skill saves a short summary to the same SQLite database the desktop app uses. The destination skill reads the selected record when invoked. Antigravity history can be saved from within its source conversation using the skill.

To install on another machine, run `cargo build --locked --bin synapse` and place the resulting `target/debug/synapse` at `~/.local/bin/synapse`. Copy `skills/synapse` into `~/.agents/skills` for Codex, `~/.gemini/config/skills` for Antigravity, or `~/.claude/skills` for Claude Code. Start a new conversation to pick up the skill.
