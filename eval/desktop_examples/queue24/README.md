# Two ordered tasks from one chat message

This is a capture from the Windows build of SwarmOS. A QA operator supplied a synthetic request to Qwen3.5 4B Q4_K_M through the real desktop composer.

> Open Calculator and calculate 19+4, then find three photos of arctic foxes

The first step opened Microsoft Calculator and read back 23 through Windows UI Automation. The app held the second review until the first result was accepted. One worker then fetched three distinct previews from Wikimedia Commons. The operator inspected the previews before accepting them. The fixture driver was restricted to this request and these actions. Its confirmations were automated during testing.

The proposal has three signed records. The reviewed order adds one. The Calculator and photo runs have seven and eleven respectively, with two more for the decisions. The private recording includes the target coordinates and image files. This shared copy omits them. All 24 records are signed with the same software identity over six distinct challenges. Comparing the bundle against the captured pin checks the ordered task inputs, results and recorded decisions. It cannot prove human presence, physical mouse clicks, truth, real time or a hardware identity.

Captured pin SHA-256

`b54ce3f5cd1ae88c2da3838624beb8c4016d50cb36d8f04cb29c17c4eb4fb1d9`

From the repository root with the verifier dependencies available, run

```sh
python -B eval/desktop_examples/check_queue.py eval/desktop_examples/queue24/evidence eval/desktop_examples/queue24/pin.json
```

When accepting evidence from another machine, supply the original pin through an independent channel and check its digest first.
