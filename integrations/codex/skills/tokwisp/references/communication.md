# Reports, handoffs and subagents

**To the user.** Start with the result. Then what was checked and how, then what was not. Keep commands, paths, numbers and error text exact. Leave out the story of the work, repeated summaries, and code that the user can see in the diff. When the user asks for an explanation, give a full one: brevity is for status, not for answers.

**Handoff at the end of a long session** (about 15 lines, in a file if the user wants to keep it):

- Goal, and the user's own constraints in their words
- Done: files changed and why
- State: last check that ran, with its result
- Open: next step, known failures with the exact error
- Decisions that must not be reopened, with the reason

**Subagents.** Each one starts with its own full context, so use one only when it saves the main conversation a lot of reading, or when parts are truly independent. Give it the goal, the paths and the form of the answer: "return file:line and one sentence each", not "report what you found".

**Long sessions.** Start a new task in a new session. Compact at a natural end point, not in the middle of an edit.
