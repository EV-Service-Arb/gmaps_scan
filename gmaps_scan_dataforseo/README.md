DataForSEO's API on an account of its host's: a request of one task ([`Account::asked`]), and what its status
codes say ([`task`]), read here once for every family of asks DataForSEO answers. What a task's result reads as
is each answering crate's own.

```text
the request refused (any status but 20000)              → Run
40102, of its task: answered, of nothing                → the task, its result empty
40101, 40103, 40105–40107, of its task: this task alone → Ask
other 401xx, 402xx, of its task: the account            → Run
20000 with `tasks: []` (seen live, billed nothing)      → Ask
the task refused otherwise                              → Ask
```
