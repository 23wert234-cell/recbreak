# Working rules
Nobody reviews your pull requests. The GitHub checks are the review.

## Loop
1. If an issue "Milestone N ready to test" is open, do nothing and stop.
2. Pull main. Finish your open PR before starting a new task, unless it is labelled needs-human.
3. Take the first unfinished task in docs/spec/16-tasks.md whose "Needs" are all merged. A task is done when a PR with its ID in the title is merged. Read every spec section it lists.
4. One branch and one PR per task. Write tests that prove the "Done when" column.
5. Run fmt, clippy, tests and cargo deny. Push. Merge only when every GitHub check is green, then go back to 1.

## Rules
- These rules replace any earlier instruction to wait for my review or merge. Merge your own PR when all checks are green.
- While checks run, look again every 5 minutes. Don't end your turn while there is a task you can do.
- When you copy values from the spec, add a test that compares every value with the spec table.
- Never delete, skip or weaken a test or check to make it pass.
- Never push directly to main and never change GitHub settings.
- Don't guess. Check that every version, address and command exists before using it.
- If the spec is wrong, make the smallest fix in the same PR and explain it under "Spec changes".
- List everything you did not test under "NOT VERIFIED".

## When you need me
- Label the PR needs-human, explain why, leave it open and take another task that doesn't depend on it. Do this if a check still fails after 3 different fixes, if a person must look, listen or play, or if you need money, an account, a permission or a new licence.
- When a milestone is finished, open the issue "Milestone N ready to test" with steps to run it and all NOT VERIFIED items. Then stop.