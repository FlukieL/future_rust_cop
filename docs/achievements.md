# Achievement ideas

These are proposals, not implemented unlocks. Statistics are installation-wide and begin
when their respective tracking fields are introduced; older saves do not provide a reliable
history of difficulty or completed attempts.

## Candidates using recorded Crime War results

- **First assignment:** complete any solo Crime War mission.
- **Back on patrol:** complete the same mission more than once.
- **Campaign veteran:** record a win on each Crime War mission.
- **Profi patrol:** record a Profi win on each Crime War mission.

Unlock decisions must use confirmed records, not inferred historical unlocks. Per-mission
win and loss counters started later than the aggregate win counter; an older zero does not
prove that the player never completed or lost a mission.

## Candidates requiring new verified measurements

- **Never give up:** win a mission after a recorded loss on that mission. This requires
  tracking result order; aggregate win and loss counters alone cannot establish it.
- **Sky Captain challenger:** complete a Precinct Assault level; track map, level and
  difficulty only after verifying the result lifecycle.
- **Unit hunter:** destroy a specified number of enemy units. The existing Precinct Assault
  score screen distinguishes walker kills from destroyed units; neither should be labelled
  as a general enemy-kill total without verifying attribution and game-mode coverage.
- **Speed response:** complete a mission under a time threshold; define pause and multi-part
  mission timing before tracking.
- **Unscathed:** complete a mission without taking damage; verify damage events, healing,
  respawns and split-screen attribution.

## Implementation considerations

- Store achievement IDs and unlock timestamps separately from game saves; version the data
  and preserve unknown or unsupported versions.
- Define eligibility for cheats, savestates, replays, network and co-op play before awarding.
  Avoid presenting local records as tamper-proof.
- Use one confirmed completion event per run; explicitly handle mission retries, quits,
  multi-part missions, score-screen redraws and crashes.
- Keep achievements optional and accessible outside the narrow widescreen side panels.
- Add migration, backup/restore and duplicate-event tests, plus isolated end-to-end tests
  for wins, losses, aborts and restart persistence.
