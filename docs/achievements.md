# Achievements

Statistics are installation-wide and start when their respective tracking fields are
introduced. Existing recorded results count, but game saves do not provide a reliable
history of completed attempts.

## Implemented

- **I Live Again:** die five times in Precinct Assault.
- **First Assignment:** complete a solo Crime War mission.
- **Campaign Veteran:** record a solo win on each Crime War mission.
- **Precinct Challenger:** win a solo Precinct Assault level.
- **Precinct Commander:** win the final level of a solo Precinct Assault map.
  This is recorded from the introduction of final-level tracking; older per-map totals
  cannot establish which level was won.
- **One For Each Year:** record 2,098 credited kills, combining historical unit/Sky
  Captain kills and newer unit, Sky Captain and opposing robot counters. Kill tracking
  is incomplete for some Crime War enemy types.

## Other ideas (not implemented)

- **Back on patrol:** complete the same mission more than once.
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
