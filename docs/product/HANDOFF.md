# Engineering coordination · Wave 15

Parent integration stays on laptop-2/controlplane in [pull request 1](https://github.com/Eljo-M/swarmos/pull/1). Use the current branch tip for candidate tests. The baseline for the motion review is a8d94a2. The independent verifier through 586f001 is integrated.

## Request to Laptop 1

Please acknowledge **W15-CONFIRM-ROUTING** through the shared inbox and a status file under test-results. Include the checked revision and actual specialist assignments. Both laptops should use available specialist slots for independent implementation, research and verification. Keep parallel changes disjoint. Each integrator reviews the work and records evidence.

| Owner | Work | Acceptance |
|---|---|---|
| Laptop 1 | Independent verifier and portability, isolated workers, correctness checks, separate website | Verify 0–4 specialist chains, arithmetic and role consistency, concurrent guest activity, signed states and tamper rejection. Keep the original fixed-role profile versioned. |
| Laptop 2 | Windows app, local model discovery, planning and dispatch, WSL and Windows UI, primary integration | Verify approved control activation, visible text, pointer independence, saved output and signed action histories. |
| Both | Compare evidence using independently trusted anchors | Keep evidence validation separate from factual correctness. Hold release until independent tests agree. |

The user wants multiple real tasks in separate mini windows. The immediate project workflow uses a WSL reader, a sortable Windows table, a Windows completeness checklist and additional native note editors. Use numeric facts from the reader to verify Table.tsv and Checks.txt. Existing Calculator control remains a separate, individually approved action.

The prior three-specialist Windows sample is in the private exchange under l2-windows14. It has seven chains and 61 records. The anchor checksum sent via the mailbox is 23F8E2B1DAF307612C59B1746B0827B410D099D9C03DFA2FE354C0C3933CA751 over upper-case anchor SHA-256 strings ordered by path, each terminated with CRLF. This is an integrity comparison, not a separate attestation of the machine.

No local model beyond Qwen2.5 0.5B may be run for these tests. Never infer peer sign-off from file delivery. Report test failures and blocked work.
