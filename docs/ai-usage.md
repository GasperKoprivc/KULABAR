# AI usage widgets

The Codex widget can open the installed Codex App Server over standard input and output after the user enables local access. It sends an initialization handshake and `account/rateLimits/read`. It classifies windows by their durations and shows a dash for a missing window. The app reads no CLI credential files, stores no Codex tokens, and keeps these readings in memory. A missing CLI, failed sign-in or changed payload leaves the last known reading and displays a warning. [Codex App Server protocol](https://developers.openai.com/codex/app-server)

Claude Code shows plan usage in `/usage`. The desktop widget has manual percentages because the documented command has no supported machine-readable subscription response for a separate app. [Claude Code usage](https://code.claude.com/docs/en/costs)

ChatGPT shows limits for the selected plan and feature. The widget uses manual entries for ChatGPT account limits. Codex has its own widget for the separately documented App Server limits. [ChatGPT and Codex usage limits](https://help.openai.com/en/articles/20001625-understanding-chatgpt-and-codex-usage-limits)

Gemini CLI shows model statistics and quota information with `/stats model`. The widget uses manual values for the session and weekly subscription windows. [Gemini CLI commands](https://github.com/google-gemini/gemini-cli/blob/main/docs/reference/commands.md)

The API balance widget uses OpenRouter's published credits endpoint and requires the user's management key in Windows Credential Manager. The widget calculates remaining credits from total purchased credits and usage. [OpenRouter credits API](https://openrouter.ai/docs/api/api-reference/credits/get-credits)
