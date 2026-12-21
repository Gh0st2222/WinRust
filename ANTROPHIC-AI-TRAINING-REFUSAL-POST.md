# Short post

**WinRust says no to Anthropic.**

We refuse to let Anthropic train on WinRust or on anything we produce: code, docs, issues, pull requests, comments. This also covers partners and third parties. A public repository is not a training dataset. An open license is not consent.

Why we say no:

- Anthropic's new "safe, open" language Rattle has limits that hurt machine-learning work. An audit found no `f16`, `bf16` or `fp8`, broken Python and PyTorch paths, and no `mmap` for model files. In the same week, Anthropic said the next Opus model will block pretraining research for everyone but its own labs.
- Anthropic bans paying users without a clear reason. Staff admit "some legit accounts got caught." The ban page says the decision is final. There is no human support line. There is no refund. People doing math and academic research get flagged too.

Anthropic trains on the work of others, then limits those same people. Trust is broken.

Read the full statement, with sources: [ANTROPHIC-AI-TRAINING-REFUSAL.md](ANTROPHIC-AI-TRAINING-REFUSAL.md).

Do not add our code to AI training sets. If you already did, remove it.
