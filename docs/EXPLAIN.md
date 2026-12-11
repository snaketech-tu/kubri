# Explain

**Explain** asks a model of your choice what a pod, an event, some log lines, a finding of Checks or a failed action means, and shows the answer beside it. It uses your own API key, or Claude Code, Codex or Antigravity if you already use one of them. Until you pick a provider in **Settings → Explain** (or `:explain`), Kubri sends nothing anywhere.

## Setting it up

**Settings → Explain** lists Claude Code, Codex and Antigravity first, under **On this computer, without an API key**, and says for each whether Kubri found it and which version, before you pick anything. The providers that take an API key or an address come below. While Explain is off, the Explain panel offers **Use Claude Code**, **Use Codex** or **Use Antigravity** for the ones Kubri found, so one click sets it up.

| Provider | What to enter |
| --- | --- |
| Anthropic | Your Anthropic API key. The model defaults to `claude-opus-5-5`; `claude-sonnet-5-5` and `claude-haiku-5-5` answer faster and cost less. |
| OpenAI-compatible | The address and model of any endpoint with OpenAI's chat completions (`…/chat/completions`): OpenAI, a gateway, or a local model. For [Ollama](https://ollama.com), use `http://localhost:11434/v1` and a model you pulled, such as `llama3.2`; it needs no key. |
| OpenRouter | Your [OpenRouter](https://openrouter.ai) key. One key reaches the models of many providers; name one as [openrouter.ai/models](https://openrouter.ai/models) lists it, or leave the model empty and OpenRouter's router, `openrouter/auto`, picks one for each question. The answer says which model wrote it. |
| Claude Code | Nothing, if [Claude Code](https://code.claude.com/docs/en/setup) is installed and you signed in by running `claude` once. Kubri runs `claude -p` with your account. The model is optional: a name like `sonnet` or `claude-haiku-5-5`, or empty for Claude Code's own choice. |
| Codex | Nothing, if [Codex](https://developers.openai.com/codex/cli) is installed and you signed in with `codex login`. Kubri runs `codex exec` with your account. The model is optional. |
| Antigravity | Nothing, if the [Antigravity CLI](https://antigravity.google/docs/getting-started) is installed and you signed in by running `agy` once. Kubri runs `agy acp` with your account. The model is optional: an id such as `gemini-4-neon-high`, or empty for Antigravity's own choice. It needs version 1.5.1 or newer. |

The address can also point Anthropic requests at a proxy or gateway.

Each provider keeps its model and address: pick another one, or turn Explain off, and picking it again brings them back, with its key. **Test** sends a short test question, with nothing from your clusters, and says whether the provider answered, so a missing sign-in or a wrong key shows before you need Explain.

Kubri looks for `claude`, `codex` and `agy` on your `PATH`, and also where their installers and npm put them, as an app started from a launcher often has a short `PATH`. The settings show the program Kubri found and its version; **Check again** looks once more after you installed one. Kubri runs it in an empty folder, with the prompt you saw on its input. Claude Code gets no tools and no MCP servers, so it only answers. Codex runs in its read-only sandbox: it may read files to answer, but cannot change anything. Kubri turns off the MCP servers, apps and plugins of Codex's `config.toml` for the question, as their tools would run outside the sandbox; while Kubri cannot read that file, Explain does not use Codex. Antigravity runs in its sandbox, in the strictest of its modes that asks before it uses a tool, and Kubri tells it that it may not read or write files or use a terminal; if it still tries to use a tool, Kubri refuses and stops it, and the question fails. A tool that Antigravity runs without asking may have started by then. Explain does not use Antigravity while its modes all run tools without asking. As Antigravity would start the hooks and MCP servers set up in `~/.gemini/config` or in its own `settings.json` with the session, Explain does not use it while any are set up there. None of them keeps the session: Kubri removes Antigravity's record of it afterwards.

In the [web app](WEB.md), Claude Code, Codex and Antigravity would run on the server, with the account signed in there. So they can be picked only when the server is started with `KUBRI_LOCAL_TERMINAL=true`, and never on a Kubri shared by a team; elsewhere the settings list them as not available here, and say why.

Each provider has its own key, so a key only ever goes to the provider you saved it for. A key never goes into the settings file and is never shown again. The desktop app keeps it in the system keychain on macOS and Windows. On Linux, and for the web server, it is kept in `explain-key-anthropic`, `explain-key-openai` or `explain-key-openrouter` in Kubri's config folder, readable only by you. **Remove** deletes it. A key saved by an older version, which kept one key for all providers, is given to the provider in the settings. A key kept in a file is removed when the provider's address changes, so a changed address never receives the key saved for the old one; save the key again for the new address.

On a [Kubri shared by a team](TEAMS.md), the settings are shared, so a member cannot set an address of their own: everyone's questions would go there. Explain uses the provider's own address, or the one already in the server's settings file.

## Using it

| Where | How |
| --- | --- |
| Any object, such as a crash-looping pod, an Event or a Deployment | **Explain…** in the action bar or row menu, or <kbd>Shift</kbd>+<kbd>E</kbd>. On pods it sits in the action bar once Explain is set up. |
| Logs | Select lines and press **Explain** (or <kbd>x</kbd>). Without a selection, the last 200 shown lines go. |
| Checks | <kbd>Shift</kbd>+<kbd>E</kbd> on a finding, or **Explain these findings…** in its menu. |
| A failed action | **Explain…** beside the error in the action's dialog. |

Kubri gathers what it knows first: the object's YAML, for a pod its likely problem, warning events and the last log lines of failing containers, for other objects their events, and for an Event the object it is about. The panel shows **exactly what will be sent**, to which provider, model and address, and nothing leaves Kubri before you press **Send**. The answer appears in the same panel, with **Copy answer** and **Ask again**.

## What is hidden

Before anything is shown or sent, Kubri removes:

- the values of Secrets (their keys stay), and the copy `kubectl apply` keeps in an annotation;
- values of environment variables whose names sound secret, such as `DB_PASSWORD` or `API_TOKEN`;
- in all text, logs included: private keys, JSON web tokens such as service account tokens, credentials after `Bearer` or `Basic`, passwords in URLs, keys with a known shape (Anthropic, OpenAI, GitHub, Slack, AWS, Google), and values after names such as `password`, `secret`, `token` or `api_key`.

They show as `<hidden>`. This catches the usual cases, not every possible one, which is why you see the prompt before it goes. Models can be wrong: check an answer before you act on it.
