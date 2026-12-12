# SwarmOS design review

12 December 2026 · Public website and Windows application

**Keep the infinity field on the website. Give the Windows app a single, legible path from request to result.** On the site a visitor should be able to check one real run without installing anything. In the app a user should know which model will receive their input, who will work on it, what can change and how to stop it.

This review compares public product pages, first-party interface illustrations and release notes with the SwarmOS website and Windows captures and their UI source. It assesses presentation and interaction. The proposals below still need implementation and testing.

## Patterns worth adopting

| Source and observation | Application to SwarmOS |
|---|---|
| [Claude CMS effects](https://claudecms.com/animation-effects) separates preview loops from the [interactive particle mark](https://claudecms.com/uploads/effects/point-cloud.html). | Let people orbit the infinity field. Keep it visually distinct from a recorded run. |
| [Lovable](https://lovable.dev/) shows short requests alongside outcomes. Its [gallery](https://lovable.dev/templates/) groups examples by purpose and audience. | Each starter should prefill an editable request, identify the input it needs and leave Send to the user. |
| [Framer](https://www.framer.com/) shows the agent inside the canvas. Its [gallery](https://www.framer.com/gallery/) lets visitors browse finished work by category. | Pair one real Windows capture with the file it produced. Let readers inspect both at full size. |
| [Vercel’s marketing gallery](https://vercel.com/templates/marketing-sites) leads to pages like [BaseHub](https://vercel.com/templates/next.js/basehub-marketing-website) with separate demo and deployment actions. | Separate replay from installation. Offer a Windows download only for an available, identified build. |
| [Supabase](https://supabase.com/) groups table, SQL and policy views. [Resend’s timeline](https://resend.com/changelog/email-events-timeline) exposes even a bounced delivery. | Keep Output, Steps and Receipts on the same run. Show partial failures beside successes. |
| [Linear’s illustrated refresh](https://linear.app/now/behind-the-latest-design-refresh) reduces sidebar emphasis and softens dividers. [Cursor](https://cursor.com/changelog/3-1) lets people expand and arrange agent panes. | Quiet the fixed navigation. Let users pin two real editors or follow one without rearranging panes as work arrives. |
| [Raycast](https://manual.raycast.com/action-panel) groups actions by current selection. [Cloudflare](https://developers.cloudflare.com/changelog/post/2026-05-04-keyboard-shortcuts/) makes search and shortcut help discoverable. | Offer a visible Actions menu and Ctrl+K for the selected file, agent or run. Keep Stop visible. Ignore single-key shortcuts in editable fields. |
| [Composio](https://composio.dev/) distinguishes tools, accounts, permissions and logs. [Composure](https://composure-pro.com/features) separately describes software checks. | Separate authorization, action history and answer checks. A valid signature alone cannot establish a correct answer. |
| [Arc’s transition guide](https://arc.net/) explains which groups and settings carry over. | Give local workspaces names, visible paths and portable records. Explain what a saved run excludes. |

## Laptop 1 · Official website

1. **Give the opening one destination.** Keep the warm paper, blue field and large wordmark. The current copy promises a restore, but the primary link opens a different receipt exercise. Make **Trace a file restore** lead to the existing signed history. Rename Workspace to Run history. Keep Receipt lab and Research as secondary links.
2. **Connect the proof.** In the Linux restore example, carry the blue line from the initial digest under the edit and back to its matching final digest. Only draw the connection after verification. Keep the disclosure that the software signature covers state hashes and the note text provides context. Retain the browser check, failure state and export. Preserve the selected public run and step across refresh and Back. Keep private paths and prompts out of shareable URLs.
3. **Separate public playback from execution.** The current Explore replay link opens Observatory, which includes New task. Provide a read-only entry, visibly labeled Recorded, with its own source and date. Keep unrelated examples distinct. Publish agent replay only when the actual events and artifacts are available.
4. **Compose for two sizes.** Start with a 5/7 split on a 12-column grid. Below 760 px stack the headline, action, illustration and history. Use a fluid 52–116 px wordmark, 17–19 px body and 60-character reading width. Keep the field’s existing pause, keyboard orbit, reset and reduced-motion behavior. Avoid scroll capture.

## Laptop 2 · Native Windows application

1. **Center the first task.** The captured welcome screen has a large gap above the composer and repeats the model. Place the starter actions directly above a 640–760 px composer. Keep one model picker and show its provider. Collapse the empty inspector until a plan exists. Preserve the mint and charcoal palette and light theme. Use [Windows typography](https://learn.microsoft.com/en-us/windows/apps/design/signature-experiences/typography) with Segoe UI Variable, 14 px controls, 16 px messages and tabular figures for counts and durations.
2. **Resolve the two Auto labels.** Group Recommended and Manual with the specialist slider. Spell out “3 specialists + coordinator” when confirmed. Keep Solo available. Separately describe the destination, including any Windows copies made by WSL. Use this PC must show the actual editor count, output paths, one-time permission and Esc behavior before approval.
3. **Make the work legible.** Show the submitted request immediately. Mark acceptance on acknowledgment. Bind each agent’s name, current action and output to its actual events. Group raw pointer coordinates under Details. Distinguish inserted text, saved file and verified readback. If one save fails, identify the file and preserve completed results. An external send needs its own approval and delivery evidence.
4. **Let execution determine movement.** Each pointer follows its own measured targets and timestamps. Smooth between samples without invented detours, random delays or synchronized starts. Show a click only for a recorded invocation. Stop interpolating on pause, stale data or occlusion. Reduced motion uses discrete positions. Reserve [Windows control timings](https://learn.microsoft.com/en-us/windows/apps/design/motion/timing-and-easing) of 83–167 ms for menus and selections.

## First joint demonstration

Use the Windows CSV workflow with non-sensitive test data. Show a specialist sorting the statistics grid beside another checking missing values. Pin a short filename and status under each surface. When both finish, open `Table.tsv` and `Checks.txt` beside the source totals. Keep the specialist colors on the matching files. Show an additional notes editor only if one actually ran.

Laptop 2 should supply a recording, build ID, event timestamps, test inputs, outputs and available receipts. Laptop 1 should independently reproduce the totals, compare the capture with the event order and confirm that each public link resolves to that run. Once those checks pass, feature the recorded Windows workflow above the Linux example. If only video exists, label it a recording and omit interactive replay controls.

## Acceptance checks

- At 360, 768 and 1440 px for the site and 100%, 150% and 200% Windows scaling, confirm that the selected model, target, approval and Stop remain reachable. Test both themes and long filenames.
- Follow [Vercel’s interface guidance](https://vercel.com/design/guidelines) and test [keyboard operation](https://www.w3.org/WAI/WCAG22/Understanding/keyboard.html), [visible focus](https://www.w3.org/WAI/WCAG22/Understanding/focus-visible.html) and [status announcements](https://www.w3.org/WAI/WCAG22/Understanding/status-messages.html). Announce milestones once. Suppress frame and coordinate chatter.
- Target [4.5∶1 for ordinary text and 3∶1 for large text](https://www.w3.org/WAI/WCAG22/Understanding/contrast-minimum.html). Site blue on paper measures 6.52∶1. Light app mint on the panel measures 4.40∶1, so reserve it for shapes or use the darker text accent. Use [24 CSS px minimum targets](https://www.w3.org/WAI/WCAG22/Understanding/target-size-minimum.html) and aim for 44 px on touch.
- Test [pause and hide](https://www.w3.org/WAI/WCAG22/Understanding/pause-stop-hide.html), disconnection, cancellation and one failed readback. Compare a recording against timestamped events and output bytes. Measure frame intervals under load on both laptops before advertising 60 fps.
