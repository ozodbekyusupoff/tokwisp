export const FAQ: [question: string, answer: string][] = [
  ['How much will I save?', 'It depends on what your agent reads. Long test runs, builds and logs shrink a lot. Short output and source code shrink little or not at all. Run your usual work for a few days and look at `tw stats`: it shows the net result, after TokWisp\'s own overhead.'],
  ['Will my subscription limit last longer?', 'It can, because fewer tokens are sent. Providers do not publish exactly how they count usage towards a limit, so we do not promise a number. TokWisp cannot add to or bypass a limit.'],
  ['Does it lower my API bill?', 'If you pay per token, yes, by the input tokens that were not sent. Output tokens cost more and are not changed. Dollar figures in TokWisp are estimates from public price lists. Your invoice is the truth.'],
  ['Can it make the agent worse?', 'That is the main risk of any tool like this. Errors, warnings, paths and line numbers are kept in every mode, the agent can ask for the full original, and if TokWisp itself fails, the original text goes through untouched.'],
  ['Are failed commands shortened too?', 'Not in Claude Code with the default settings, because it lets no hook replace the output of a failed command. TokWisp would have to start the command itself. You can turn that on with the `wrap` setting, also for Codex, Gemini CLI and Cursor, where no command output is shortened without it. It is off by default because a rewritten command can slip past a deny rule that was given on the command line or by a server.'],
  ['What data leaves my computer?', 'None through TokWisp. There is no account, no telemetry and no cloud part. Your agent keeps talking to its own provider as before.'],
  ['Which agents work?', 'Claude Code, Codex, Cursor, Gemini CLI, OpenCode and VS Code, and any client that speaks MCP. They are not all equally tested. The integrations list says which is which.'],
  ['Which systems does it run on?', 'macOS, Linux and Windows. It is one binary written in Rust and needs no runtime. Installing through npm needs Node.js.'],
  ['Does it slow the agent down?', 'Compression runs locally, without a model or a network call. The dashboard shows the median and the slowest 5 percent on your machine.'],
  ['How do I install it?', 'Run the install command, then `tokwisp init`. It finds your agents and shows every change before it makes it.'],
  ['How do I remove it?', '`tokwisp uninstall` takes out exactly what init added and restores your earlier settings. Add `--purge` to delete the stored data too.'],
  ['What does it cost, and what is the license?', 'Nothing. TokWisp is free and open source under the MIT license. There is no paid plan, no trial and no account.'],
];
