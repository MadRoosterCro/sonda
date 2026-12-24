# Project facts

This document holds the facts about Sonda. If it disagrees with `PROCESS.md` about a
fact, this document wins.

## Purpose

Read-only diagnostics for BMW F/G-series cars over an ENET cable. Fully local.

## Stack

- Rust, edition 2021, stable toolchain.
- Cargo workspace with three crates:
  - `crates/sonda-core`: library. Protocols, allowlist, readers, recorder, simulated
    car. No user interface and no process spawning.
  - `crates/sonda-cli`: the `sonda` binary. Arguments, printing, files, Ctrl+C.
  - `crates/sonda-app`: the Tauri 2 app. Rust commands in `src`, the window in `ui`.
    The window is plain HTML, CSS and JavaScript: no Node, no bundler, no web fonts.
- Plain `cargo build` and `cargo run` skip the app (`default-members`), because it
  pulls in the whole GUI stack. Use `-p sonda-app` or `--workspace` to include it.

## Commands

Run from the repository root. A change is done when all of these pass, in this order:

    cargo check --workspace --all-targets
    cargo clippy --workspace --all-targets -- -D warnings
    cargo test --workspace
    for script in crates/sonda-app/ui/*.js; do node --check "$script"; done
    node --test "crates/sonda-app/ui-tests/*.test.mjs"
    npx --yes jscpd@5.4.4
    cargo fmt --check

GitHub runs these on every push to `main` and on every pull request that touches more
than documents (`.github/workflows/checks.yml`, read-only access to the repository).
Four jobs run side by side on Linux: the window scripts with the check for repeated
code, the formatter, the core with the command line, and the app. Linting stands in
for `cargo check`. Built dependencies are kept between runs. The app's code for
macOS alone (the Settings menu item, keeping the computer awake) is not built there,
so it is checked on a Mac before a commit.

Installers are built only when asked for (`.github/workflows/release.yml`, read-only
access to the repository): a push to the branch `release` builds for Windows, macOS
and Linux, a push to `release-windows`, `release-macos` or `release-linux` builds for
that one, and a run started by hand builds what it is told. Each build runs the tests
on its own system first and bundles with a fixed version of the Tauri command.
Nothing is published and nothing is signed: the installers stay with the run, to be
downloaded from it.

Run the app in development with `cargo run -p sonda-app`.

`jscpd` looks for repeated code in `crates` and fails on any passage of 80 tokens or
more found twice (`.jscpd.json`; files copied from the design system and the chart
library are left out). It is fetched by `npx` when run and is no part of the build.

`cargo fmt` runs last. If it rewrites files, repeat the checks before it. The two
`node` lines need Node 22 or newer on the developer's machine; the app itself does not.

## Architecture

- `safety`: the allowlist. The only definition of what may be sent.
- `transport`: `Car::request` is the single path to the car. It checks the allowlist
  before sending. The links check it again.
- `hsfz`, `doip`: the two wire protocols. `net`: shared socket helpers.
- `discovery`: finds the car by UDP and opens a link.
- `elm`: an ELM327-compatible OBD adapter as a link, for the command line's
  `--adapter`. The adapter is reset and set up for BMW's addressing on the
  diagnostic CAN bus (500 kbit/s, 11-bit identifiers, requests under `0x6F1` with
  the module's address first, answers under `0x600` plus the module's address with
  the tester's `0xF1` first), with the commands the adapter's datasheet gives for
  it. A request goes out as one frame of at most six bytes, which every request
  Sonda makes fits; a longer one is refused. The adapter answers a module's first
  frame itself and the link puts a long answer together. A device that does not
  greet as an ELM327, or lacks a command, fails the connection. What was left on
  the line is dropped before the adapter is reset. The adapter is told to listen
  as long as the caller waits, up to about a second, and takes the next request
  only after that. When it says nobody took the frame or that the answer was
  damaged, the module gave no answer; when it says the bus or itself failed, the
  connection did. A request to every module lets the engine's long answer go on.
  The connection reads the chassis number from the engine, and a USB adapter is
  tried at 38400, 115200 and 9600 baud. The allowlist is checked here again.
- `serial`: the serial device an adapter is behind, opened with the `serialport`
  library: raw bytes, eight data bits, no parity, one stop bit. Only a plain name
  under `/dev/` is opened, on Windows only `COM` and a number, and on macOS not
  the `tty.` name of a device, which would wait forever. It also lists the serial
  devices the system knows, by path, name and whether each is on USB or
  Bluetooth, without opening any; the list stays in the window.
- `uds`, `pids`: reading identifiers and OBD values, and decoding them.
- `faults`, `versions`, `record`: the three readers. They return data, they do not print.
  A fault's stored record is kept raw. Its `km` field holds the distance on the clock
  in the first stored record, read only from record 1 of the fault that was asked
  about, when it opens with the two values seen on one real car (a 2019 G20 320d,
  where it agreed with the clock), and null otherwise. What a module with several
  records per fault sends was not seen. The saved JSON and text reports carry it,
  and the app shows it.
- `session`: connect to a real or simulated car and identify it. Shared by the
  command line and the app, together with `faults::collect` and `versions::collect`.
- `analysis`: reads a recording back and pairs actual with commanded values. A
  stretch is marked when actual is more than 15 % from commanded for at least 1
  second and by more than a fixed amount per value (10 kPa boost, 50 bar rail, 5
  points for percentages). These limits are assumptions of this project, not BMW
  figures.
- `progress`: the steps of a slow read (module scan, then one step before and one
  after each module), as text for the terminal and as data for the window. The caller
  answers each step with whether to go on; a read told to stop ends before the next
  module with the `Stopped` error and sends nothing more to the car.
- `codes`: says what a fault code means, from `sonda-core/data/fault_codes.csv.gz`,
  Sonda's table of fault descriptions, which is built into the program. The table is
  large (about 240,000 rows, 48 MB as text), so it is kept compressed and read
  through once per fault read for the codes that were found, never held in memory
  and never written to disk. A code can have a row for each kind of module that uses
  it. A fault gets a `meaning` (`text`, `module`) only from a row about the kind of
  module it was read from, and among those the row marked for the G20 before one
  marked as likely for it before the rest. When the table has the code only for
  other kinds of module, the fault gets those rows as `possible` and no meaning: the
  words of another module are never chosen. The engine module is a diesel or a
  petrol one and the table words them apart: where both have rows for a code
  and their words differ the fault says it `depends` on the engine and gets the engine rows as `possible`,
  each with its `engine`, since the car does not say which it has. Rows marked as
  German only are left out. The words are English and are not
  translated. `faults::collect` adds both to the report; the text report prints the
  meaning under the code and each possible one after "possibly", and `faults_*.csv`
  has it in the `description` column. Each fault also carries `lamp`, whether its
  status asks for the warning lamp.
- `cars`: knows a car by the first seven characters of its VIN, the maker and the
  type code, from `sonda-core/data/cars.csv`, which is built into the program. A row
  gives a name, the engine's power and the mass, each only when confirmed, and says
  where it came from. The connection check passes a recognised car's name and
  figures to the window, which fills the settings the user left empty. A row is
  added only from a source that may be reused, named in its last column. Most rows
  come from the VIN patterns of NHTSA's vPIC database of December 2026, which is in
  the public domain: BMW, MINI and Rolls-Royce cars sold in the United States, with
  power converted from horsepower. A type code that vPIC gives more than one model
  for is left out. European types come from the open data of the Dutch vehicle
  authority RDW of December 2026, also in the public domain: the variant of the
  type approval is the type code, and such a row has no maker and stands for its
  type code under any maker the table names, after a row that names the maker. A
  known car carries its type code, by which the window tells two cars of one name
  apart. The name is the
  one most cars of the variant are registered under, as the register spells it.
  Power is given only where every approval of the variant has one energy source
  and one figure. Mass is the mass in running order, which counts the driver: the
  middle of the lowest and the highest approved, left empty when they are more
  than 60 kg apart. Five 7-series variants registered at 3,365 to 3,825 kg
  under plain names (GP61, GP81, HP41, HP81, LK21) are left out on purpose: they
  look like armoured cars, and a later import must leave them out again. That the variant is the type code was checked on a handful of
  types, among them one read from a car.
- `timers`: how long the car took through a few usual ranges of road speed in a
  recording: 0 to 100, 80 to 120 and 100 to 200 km/h. The moment a speed was passed
  is placed between two rows in proportion, so a time is good to a few tenths of a
  second. A run begins where the speed last left its start. It ends without a
  time when rows are more than a second apart or their time does not move forward,
  when the speed falls more than 2 km/h under its highest, or when it stays under
  its highest for more than three seconds, so ordinary driving is not timed. For
  each range the analysis reply carries the best run in `timers`, with `pull`
  saying whether the pedal was down for all of it, counted from the first row the
  car was past the start in; a run that was goes before a quicker one that was
  not. `pull` is null when the recording has no pedal value. All three ranges are
  told, in their order; one without a run has null figures. A run carries its own
  readings from two seconds before it to two after, as a pull does. The window
  shows them in a card under the estimate of power (`ui/accel.js`): three rows,
  the time to one decimal, the state by shape and word. A row with a run opens
  the charts on it, the third choice of the chart's head: the run between two
  dotted lines over a grey band, the speed panel on, stepped through with the
  keys of the pulls. Its picture is named `_a0-100`, `_a80-120` or `_a100-200`,
  and the printed page has the same rows as a table.
- `wheel`: estimates power at the wheels from a recording, from how fast the car
  gained speed inside one gear, for a mass the user gives. Speed is taken from engine
  speed and the gear's ratio, because road speed comes in whole km/h. Rotating parts
  are counted in by a textbook rule that grows with the gear's ratio, for a typical
  tyre. A stretch whose ratio slides is left out as coasting or slip. Only pulls
  count: the pedal near the furthest it went in the recording, or on a car without a
  pedal value, speed being gained. The headline is the middle one of the three
  strongest pulls. Without a figure, `missing` says why: `stretch`, `slow` (rows too
  far apart) or `gentle` (no pull). The app's analysis reply carries it as `power`,
  with `car_known` saying whether a mass was given.
- `power`: holds sleep off while a recording runs, on macOS with the system's own
  `caffeinate`. Shared by the command line and the app.
- `drive`: the recording loop with automatic reconnect. `files`: names and writes
  reports. Both are shared by the command line and the app.
- `sweep`: asks one module for every data identifier in a range and keeps each one
  the module does not plainly lack: its bytes, the refusal code when it refused
  for another reason, or a note that it stayed silent. It tells which identifiers
  exist, not what they mean. A silent identifier is asked once more after the link
  is emptied, and after five in a row the module is asked whether it is still
  there. What was read is kept and saved when the link breaks or Ctrl+C is
  pressed. With `--hide-vin` a value that holds the VIN is not written out. The
  file's first line says which module was asked and how far the sweep got. The
  same module compares two saved sweeps, which needs no car: it lists the
  identifiers whose value differs or that only one has, among those both asked
  for. It refuses a file that is not a sweep and two sweeps of different modules,
  and leaves out a value hidden in either.
- `sim`: a simulated car used by `--sim` and by tests.
- `i18n`: English and Croatian interface strings, written next to the code that uses
  them as `tr("English", "Hrvatski")`.

App:

- `sonda-app/src/commands.rs`: one function per thing the window can ask for. Each
  connects, reads and returns JSON. `src/lib.rs` exposes them to the window, holds the
  stop flags for a recording and for a module read, and on macOS adds Settings to the
  app menu.
  A fault or software report says `engine_silent` when the engine module is not
  among the modules read or gave no answer at all (such a module carries `silent`; one
  that refused the read did answer). The window and the fault text file call that
  read incomplete: on G-series cars it happens with the engine off, and the gearbox
  and stability modules are missing with it.
- `sonda-app/src/history.rs`: marks the faults that the newest saved report of the same
  car did not have. It reads Sonda's own `faults_*.json` files in the output folder,
  compares chassis number and simulated or real, and stores nothing new. A hidden
  VIN is the same for every car of one model, so nothing is marked when the VIN is
  hidden in this report or in the newest one that could be the same car. Faults of a
  module the earlier read could not read are not marked either. In the same way it
  marks a module whose programming date, software units, calibration id or check
  number differ from the newest saved `versions_*.json` of the same car that read
  that module, with the earlier date. A software list that was not understood is
  not compared. The saved files carry no marks. For the Software screen's "Before
  and now" view (`ui/versions.js`, the design system's ScreenSoftverUsporedba) it
  saves what differs from the newest earlier read as `software_changes_*.csv`
  (`export::changes`: one row per field that differs, one row for a module with
  none), when there is an earlier read, and
  also compares the new read with each of the ten newest earlier ones, module by
  module: the programming date, every software unit by its kind and number, the
  calibration id and the check number, a module that is new and one that answered
  before and does not now. A module one of the two reads did not ask is left out:
  a read of the engine and gearbox alone says nothing about the others. The
  calibration is compared only when both reads got any. The window shows and
  prints only what differs; the saved files do not hold the comparison.
- Two recordings can be compared in the Analysis view (`ui/compare.js`, the design
  system's ScreenUsporedba): with exactly two selected in the list, the older is A
  and the newer B. A table gives the pulls, those with a drop, those with a
  deviation, the estimate of power and the three timed ranges, with B less A; the
  count of pulls is never subtracted, and two times are subtracted only when both
  were driven at full throttle. Under it one pull of each recording is drawn on
  the same charts, counted from where full throttle began, A solid and B dashed;
  a panel is drawn only for a value both recordings have, and of a panel with
  several values the first. No commanded value, drop or deviation is drawn there.
  The window analyses the two files again for it and stores nothing. It warns
  when the chassis numbers differ; with their ends hidden, two cars of one model
  cannot be told apart and no warning comes. Its charts are saved as a picture
  like any other, named after both recordings and their pulls
  (`chart_cmp_<A>_pNN_<B>_pNN.png`, `chart_SIM_cmp_...` when either is
  simulated), with the two recordings named in the head as the legend and no
  VIN. While a comparison is open the printed page holds it in place of the one
  recording: the two rows, the warnings, the table, the note and the charts.
- `sonda-app/ui`: `strings.js` (interface text), `settings.js` (what a setting may
  be), `render.js` (JSON to DOM), `app.js` (navigation, calls). The Analysis view has
  three of its own: `library.js` (the rules of the recordings list, no page needed),
  `shelf.js` (draws the list pane, notice and dialog) and `analysis.js` (which
  recording is open, selection, moves and keys). Their tests are in
  `sonda-app/ui-tests` and run with Node's own test runner, with no package to
  install. Text is always inserted as text, never as HTML.
- `tip.js` draws every tooltip: one bubble for the window, shown after half a
  second of hover, at once from the keyboard or just after another, above its
  element or below when there is no room, never outside the window, and closed
  by Escape without closing anything else. No element uses the native `title`.
  A button with words has a tooltip only for its shortcut, and then the keys alone.
  A short form is explained where it first comes up on a screen and is plain words
  after that. The chassis number in the connection bar is copied by a click, in
  the form it is shown.
  A fault row shows its code, description and stored data; what its status means
  is the tooltip of the status mark. The description carries the mark "EN" when
  the interface is in another language, and "Warning lamp on" when the car asks for
  the lamp. A row with more to say has a mark at its right end and opens by click,
  Enter or Space into a row beneath it, set in under the description: what the
  code may mean when the table does not choose (each with its engine and kind of
  module), the car's other flags, and the stored record, each part under its
  title. One line under the list says that a description is a pointer and not a
  diagnosis. The saved report and the printed page carry every flag. Croatian
  dates in figures are put together by the app
  ("21. 12. 2026."), because WebKit leaves their spaces out.
- `recording.js` is the Recording screen while a recording runs, as the design
  system's `ScreenSnimanje` sets out: the duration counted from the first row (it
  goes on through an outage), the rows, and the read rate as the mean of the last
  ten seconds, outages left out, beside the rate asked for; then up to eight values
  as tiles with their last half minute, and folded away the names of everything recorded and of
  what the car does not give. The core chooses the tiles (`analysis::tile_values`:
  a fixed order, the next of the list in place of a value the car lacks) and the
  names (`pids::named`), and a recording sends every row to the window as it does
  for the live view. The connection bar says on every screen that a recording
  runs and for how long, or that it has no car. While it runs the only action is
  to stop it; when it ends the screen says that it is saved, with its duration and
  rows and the way to its charts. A tile is marked stale once its value is two
  seconds later than its own pace, since slow values are read only on some rows.
  While the read rate is under 3.5 rows a second, the least the power estimate
  needs, the screen says so under the rate, and the saved confirmation says it of
  the whole recording, outages left out. While nothing is recorded the only action
  is to start; beside it stands the rate that will be asked for with the way to
  Settings, and under it the newest kept recording with the way to its charts,
  also when no car is connected. In a
  narrow window the top bar keeps the connection's state; the bar under it says
  that a recording runs and for how long, and that the car is simulated when it is,
  with a button to stop it on every screen but Recording. A window loaded again
  during a recording asks the core what it has (`is_recording`: the event that
  opened the recording, its newest row and the number of rows, kept in
  `commands::Seen`) and shows the tiles at once.
- The content security policy allows only the app's own files and the bridge to Rust.
  Object prototypes are frozen (`freezePrototype`). Settings read from storage are
  untrusted: only known keys of the right type are kept.
- Look: the Sonda design system is the only source for it. `ui/tokens.css`,
  `ui/components.css` (the `sd-` classes) and `ui/fonts` are copied from it unchanged;
  change them there, not here. `ui/style.css` holds layout only: no colour, radius,
  shadow or motion of its own. `ui/theme.js` sets light or dark from the system or from
  the Theme setting and runs the design system's theme transition. `ui/trace.js` draws
  the charts with uPlot, as the design system asks: panels on a shared time axis, a
  cursor that moves through all of them, and a deviation as the fill between commanded
  and actual. Colours are read from the tokens and the charts are redrawn when the
  theme changes. There is no state band above the panels, because a recording holds
  no gear or full-throttle state to show there.
  A recording is charted in eight panels of a fixed order, which the core names
  (`PANELS` in `analysis.rs`): power at the wheels, boost pressure with the intake
  pressure as its second line, torque, engine speed, rail pressure, positions (pedal,
  EGR and turbo vanes, which share percent), air flow and speed. Values share a panel
  only when they share a unit; the second and third line of a panel have their own
  colour and end mark, and are named where they end. The power is an estimate, and its
  panel and its line always say so. At most four panels are shown, the first four
  until the user chooses otherwise in the "Panels" menu in the head of the chart
  (`ui/panels.js`, the design system's `PanelPicker`); the choice is a setting and
  holds for every recording. A panel in which the recording has a deviation is shown
  by itself for that recording, in place of the last shown panel without one when four
  are on, and the stored choice is not changed. The user can turn it off for that
  recording; the text of the deviation under the chart then offers to show it. The
  last shown panel cannot be turned off. A panel the recording has no values for is
  offered but cannot be ticked, and when it has none of the shown ones the chart says
  so and points to the menu. The screen draws two of the shown panels the recording
  has values for, those with a deviation first, and the large view all of them. The
  first choice of the version before, which every save wrote down, is read as none.
  Torque is charted in percent, as the car gives it.
  Every deviation is also written as text under the chart, whichever panels are drawn.
  The icon button in the head (and the F key, or a double click) makes the charts
  large, as the design system's `ScreenGrafVeliki` sets out: the panels over the
  whole content area, the figures under the cursor by the lines, and the list of marked
  stretches, which moves the cursor when clicked. The arrow keys move the cursor a
  sample, with Shift a second. Esc or the icon puts the screen back. Nothing is dimmed
  or switched off: the navigation and the connection bar stay.
  Under the cursor the figures stand in rows at the right of the panel, in the order
  of its lines and not by their height, so no row moves as the cursor does: each line
  with its mark, its commanded value in a grey row of its own under it, and inside a
  marked stretch a row with how far off it is. A line joins two samples only when
  they are no more than three sample periods apart, and at least a second; over a
  longer hole the line is broken, and a sample with a hole on both sides is a dot.
  The core decides where the holes are, on the samples as read, before it thins a
  long recording to the lowest and highest of each run, and no run reaches over a
  hole; a recording with more than 200 holes is parted only at its longest. In a
  hole the rows under the cursor carry no figure, and the arrow keys step over it.
- Live values have a Table | Chart switch, as the design system's `ScreenUzivo` sets
  out; the table is the usual view and the choice is kept. The chart reads the
  engine's values again and again at the recording rate through the recording loop
  run without a file (`Plan::watch`, the `start_watching` and `stop_watching`
  commands, rows as `watch` events), with the same read-only requests a recording
  makes. Nothing of it is saved. Up to four values are charted, each in its own panel,
  over the last 30 s, 2 min or 10 min; Freeze stops the drawing while the reading goes
  on; the chart is drawn at most five times a second and a lost connection breaks the
  lines. The reading starts when the chart is shown and ends when the view is left or
  another read starts; it does not run during a recording, and starting a recording
  waits for it to end.
- The analysis finds the pulls of a recording (`sonda-core/src/pulls.rs`): the
  accelerator pedal at nine tenths or more of the highest reading in the recording
  for at least 2 seconds (a recording whose highest reading is under 70 % has no
  pulls), where a lift shorter
  than 0.5 s, as in a gear change, does not end the pull, and pedal readings more
  than 2 s apart are not one pull. The limits are Sonda's own and are constants in that file.
  The report holds the pulls as seconds from and to, or null for a recording without
  the pedal. On the one real drive at hand the pedal reads 91 % when fully pressed,
  which is why the limit is a share of the highest reading and not a fixed percent.
- Each pull is checked for a drop (`sonda-core/src/drops.rs`): the engine giving
  less part way through although the pedal stays down. A deviation needs a
  commanded value and this car gives one for a single value only; a drop compares
  a value with itself, so it also shows where the engine computer asks for less.
  Rail pressure, boost pressure and air flow are watched. A drop is at least two
  of them lower by a tenth or more, median of the two seconds before a moment
  against the two seconds after it, while engine speed is not lower by more than
  a twentieth (a gear change). Of several moments the deepest is told. In the
  report each pull has `drop` with `state`: `drop` (with its second `at` and, for
  each value that fell, the medians `before` and `after` and the `percent`; the
  watched values that did not fall are in `held` with their medians),
  `steady`, or `unchecked` with `why`: `short` for a pull under four seconds,
  `missing` for a recording without engine speed or without two of the three
  values, `sparse` where they are read too seldom to compare anywhere in the
  pull. A fall of engine speed between two readings is taken for a gear change
  too, since medians hide one in a gear where the speed climbs fast. The limits
  are Sonda's own, taken from two recordings of one car.
- Each pull has its own `traces` in the report: the charted values round it as
  they were read, by the id of their trace. The traces of the whole recording
  are thinned to about 800 points, which over a long drive leaves a pull with a
  handful; an open pull is drawn from its own. The estimate of power has none,
  and in an open pull each of its points is drawn when there are under 30.
- The window shows the drop (`ui/drops.js`) as the design system's ScreenPad sets
  out. The summary has two rows, the pulls with a drop and the pulls with a
  deviation, each with its own shape, and never says nought for a check that
  was not made. The strip of pulls has a mark under each pull, the list beside
  the charts holds drops and deviations together, and an open pull has the
  drop's line, the levels before and after it and a table of the three values.
  The panels of the values that fell show themselves, as one with a deviation
  does. The saved picture and the printed page tell the drop too. The list of
  recordings says in how many pulls a drop was found, kept beside the count of
  pulls (`src/recordings.rs`), and nothing when no pull could be checked.
  How far a panel's values fell stands in the panel's title, after the unit: the
  shape, the word and the deepest fall among them. Nothing is written in the
  drawing. The strip's legend is a row of its own under the marks.
  A drop with no deviation in its pull gets a sentence: one when the
  recording has no deviation at all, another when it has one elsewhere. A sentence
  that counts pulls takes the word's form from `Intl.PluralRules`, and of a single
  pull it speaks without numbers. In the list of findings a pull's number and the
  seconds are tied to their words, so a narrow row breaks only at the dots.
- The window shows the pulls (`ui/pulls.js`). The summary counts them and says in
  how many a deviation is; a recording without one says "0 full-throttle pulls" and
  is told as before. The head of the charts starts with a switch between
  the whole recording and its pulls; beside "Pulls" stand two arrows and the place
  ("2 / 14"), and the switch goes back to the pull last looked at. The keys are ","
  and "." for the pull before and after and "0" for the whole, the same on every
  system; PageUp, PageDown and Home do the same from the charts where a keyboard has
  them. The head names the day only in the large view, in a short form when room is
  short, not at all under 640 px, and breaks into a second line between the switch
  and the tools. A strip above the panels shows every pull on the time line of the
  whole recording, in both views: each is a button with its number where it is wide
  enough, a tooltip with its time and length, and the open one marked. Tab stops at
  one pull and the arrow keys reach the others. The picture of a pull keeps its
  band of full throttle. A pull is drawn with a second before and after it and its
  seconds counted from its start. The deviation
  list names the pull of each row, and a click opens that pull. A picture of one pull
  is titled "Pull n of m" and its file name ends in `_p` and the pull's number. A row
  of the recordings list says after its duration how many pulls an analysis found; the list's cache
  file keeps that count.
- Dates in English name the month and put the day first ("22 Dec 2026"), on the
  screen, in a picture and in print; Croatian keeps "22. 12. 2026.". File names keep
  their stamp.
- Panels stacked on one time axis show that axis once, under the last of them, on
  the screen and in a picture. Each has 150 design pixels for its lines, and the
  value axis is stepped so that it has at least three figures.
- The charts of a recording, and the live chart once it is frozen, are saved as a
  picture (`chart_*.png`) with the button in the head of the chart or with Cmd+Shift+S
  (Ctrl+Shift+S), as the design system's `ChartExport` sets out. The window draws the
  picture itself (`ui/picture.js`): from the data with uPlot and text on a canvas, not
  from the screen, always in the light theme on white, 1200 design pixels wide at
  twice the density, with every shown panel over the whole recording or the shown
  live window, a hatch for a deviation, the largest deviation as one sentence (with
  how many there are when there are several; none on a live picture), and a head and
  a foot. The live picture says when the chart was frozen: the clock is noted at that
  moment, because the chart itself only counts back from "now". The core writes the
  bytes (`picture.rs`) only when they start as a
  PNG does and are under 16 MiB, beside the recordings, as
  `chart_<the recording's stamp>.png` or `chart_live_<stamp>.png`, and never over a
  file: a second picture gets `-2`. The picture of a recording has the VIN the
  recording was noted with, hidden while "Hide VIN" is on, and none for a recording
  from before the note: the car connected now may be another. The live one has the
  VIN of the connection as it is shown.
  A picture is of what is shown: the whole recording, titled with its date, or one
  pull. After a save a row under the chart shows the file,
  "Show in folder" and "Copy image" (the page's own clipboard call, not seen working
  on any system yet; where the window has no such call, or it failed once, the button
  is not shown); it goes when the panels, the recording or the live chart change.
  A failed save says why above the chart, with "Try again" and "Save as…".
- When a read cannot be saved, "Save as…" beside "Try again" opens the system's
  folder dialog (the official `tauri-plugin-dialog`, called from Rust), writes the
  files into the folder the user picks and shows that folder. The files keep the
  names Sonda gave them. The plugin registers its own commands and replaces the
  page's `alert` and `confirm` with calls to them; no capability names those
  commands, so the page cannot use them, and the page's scripts must not call
  `alert` or `confirm`. A read saved in another folder takes no part in the
  comparison with earlier reads, which looks only in Sonda's own folder.
- Printing (the Print button in the saved row, or Cmd/Ctrl+P) lays out what was read
  as the design system's `sd-print` page and opens the system's print dialog through
  the window's own `print`; that dialog also saves a PDF, and there is no PDF library.
  The page is always light. It holds only what was read in this session: the car as
  the connection check or the fault read gave it, every fault whatever the filter,
  the software dates with the verdict, and of the open recording the summary and up
  to three charts of the largest deviations, hatched. Mileage and a "logged at" column
  are not printed because Sonda does not read them. With "Hide VIN" on, the page
  has the VIN as the core masks it and says so under the vehicle's data; it prints no
  module serial numbers and no file names. The page is not broken into sheets by the
  app: the design system's stylesheet asks for "n / m" through `@page` margin boxes,
  which the macOS web view does not draw, so there the paper has no page number. The
  sentence that Sonda only reads and the day of the read stand once, at the end.
- A hidden VIN keeps its first 10 characters and has a dot (`•`) for each of the last
  7, the same on screen, in files and on paper (`mask_vin`). Files saved before had
  stars there and are still recognised.
- Under 760 px the navigation folds into a top bar with a menu button, the name of the
  screen and the state of the connection; the page then leaves out its own title and
  connection bar. That the car is simulated is then said in a bar of its own
  (`sd-simbar`) under the top bar, on every screen. Tables are stacked there and never
  scroll sideways: the live values become a list (`sd-vals`) of name and value with
  its unit, over the PID with the column and the raw bytes, one row per value. A PID
  of several values has a row for the group with the PID and the bytes once, in the
  list and in the wide table. The unit comes from the column's name (`pids::unit_of`).
- Shell: navigation on the left with Settings at the bottom, the connection bar on
  top. All settings are on the Settings view (Cmd+, or Ctrl+,). The window uses an
  overlay title bar on macOS and gets the theme's background colour before the page
  draws; that colour follows the system, not a theme chosen in Settings.
- The Connection view lists what is checked before a read: an adapter with a
  169.254.x.x address, the car found, the engine module answering. Its outcome is a
  confirmation with the VIN and protocol as proof. A switch at its top chooses
  between the ENET cable and an OBD adapter (`ui/adapter.js`, the design
  system's ScreenVezaAdapter), and the choice and the adapter's device are kept
  with the settings. With the adapter chosen the view lists the serial devices
  found, with a row for a typed path, and connecting is told in three steps:
  the device opened, it greeted as an ELM327, the car answered; the step that
  failed carries the message, and under it, in a row of its own, what the system
  or the core said. For a device the system would not open the advice follows the
  reason, which the core tells from the serial library's kind of error: missing,
  denied, held by another program (told on Unix only), or none of these. A check
  that could not be made at all says so under the Connect button. The car counts
  as answering when the engine, the
  gateway or the gearbox answers TesterPresent. With the adapter chosen the
  cable is never tried in its place, not even when no device is named. The
  connection bar says what the car is reached through, and the print does too.
  A fault read that is not the whole car says in its `incomplete` note, as
  `beforeVia`, when the read before it went the other way (told by the `link`
  the saved report holds), and the window and the text file put "(by cable)" or
  "(by adapter)" beside the earlier count.
- Views that read the car show one of three states: not connected, reading, or a
  result. They offer no read until a connection check has reached the car. A loader
  appears only after 200 ms and then stays at least 400 ms.
- Numbers are formatted with `Intl.NumberFormat` for the chosen language, and the
  programming dates on the Software screen with `Intl.DateTimeFormat`. Saved files
  keep the dates as the car's modules give them.
- The interface is in English by default with Croatian as an option. The design system
  is written for Croatian only; the owner chose both languages earlier.
- Icons in `icons/` are generated from `icons/sonda-app-icon.svg` with
  `cargo tauri icon icons/sonda-app-icon.svg`, run in `crates/sonda-app`. That needs the
  Tauri CLI (`cargo install tauri-cli --version "^2"`), a tool on the developer's
  machine and not a dependency of the build.
- Known gaps against the design system: the connection confirmation has no module
  count (the check does not scan modules), live readouts have no range bar or trend
  line (no ranges are known), the Live values view is a one-off table and not
  readouts, and of a fault's stored record only the distance is shown (see below).

- The app saves reports and recordings to `Documents/Sonda`. Recording runs on its
  own thread and reports to the window through `record` events.
- Each read of faults, software and live values is also saved there as a table for a
  spreadsheet: `faults_*.csv` (a row per fault, and one for a module without any),
  `versions_*.csv` (a row per software unit) and `values_*.csv` (a row per value,
  then the values the car did not give). `src/export.rs` writes them. Column names
  are English in every language. The files are UTF-8 with a byte order mark. In
  English they are comma separated with a decimal point; in Croatian the cells are
  parted by a semicolon and numbers have a decimal comma, which is what a spreadsheet
  set up for Croatian opens in columns. Recordings (`drive_*.csv`) are always comma
  separated with a decimal point, because Sonda reads them back. A recording that is
  kept starts with one line before the header, `# vin=<VIN>`, hidden as everywhere
  else when "Hide VIN" was on as the recording began; a VIN that could not be read
  leaves the line out. Lines that start with `#` before the header are skipped by
  everything that reads the table, so recordings from before the note still open. A
  recording of a real car has one more such line, `# via=cable` or `# via=adapter`,
  for what it was made through; Analysis shows it as a chip, and the comparison
  of two recordings as its first row when the two differ. A
  Sonda from before the note does not open a recording that has it. Turning "Hide
  VIN" on later hides the VIN where Sonda shows it and does not rewrite the file. A cell that a
  spreadsheet would run as a formula
  (text starting with `=`, `+`, `-` or `@`, also after blanks, or with a tab or a
  carriage return) gets a leading `'`. Hex codes are written with `0x` in front, so
  `08` or `123E45` stays text. A programming date from a software list that was not
  understood goes into the note, not the date column. When the engine module did not
  answer, the last row says the read is incomplete. The chassis number follows the
  "Hide VIN" setting, as in the other files. Live values were not saved at all
  before; they are shown also when the table cannot be saved.
- Saved row: under each of these results a quiet row says when the read was saved and
  names the table, with "Show in folder". There is no export button: saving is
  automatic. When saving fails, a notice above the result gives the reason and "Try
  again"; the result stays on the screen. The unsaved files are kept in the app's
  memory by kind of read, so trying again never reads the car, and the window can only
  ask for them to be saved, not send content to write. Numbers, percentages and dates
  in the window go through `Intl` in the language of the interface.
- A fault read that is not the whole car says so. When the connection drops after
  a module gave its faults, the core keeps what it has and marks the modules it
  did not reach as `unreached`; a module that had given its codes keeps them, with
  the stored data it lacks said to be lost, and is marked `cut`. The report's
  `dropped` is true when any module is `unreached` or `cut`. When no module gave its faults the
  error stands as before, and `sonda faults` ends as a failure after saving what it
  has. Only a connection the system reports as broken is told this way; what a
  pulled cable looks like was not tried on a car yet. The app
  compares the read with the newest saved one of the same car and writes
  `incomplete` into the report when the connection dropped or a module that gave
  its faults last time did not now: `dropped`, how many `answered` now and `before`,
  and the `silent` modules. A module that gave no answer is missed in that one
  read only. The modules a dropped read did not reach are still expected in the
  read after it.
  The JSON file holds it, the text report says it in its
  first lines and the table in its last row. The screen shows it as the design
  system's ScreenGreskeNepotpuno sets out: a notice above the filter with "Read
  again", the word "incomplete" beside the counts, and its own words when no fault
  was found. A silent engine keeps its own warning, which then lists the other
  missing modules. With the chassis number hidden there is no earlier read to
  compare with, so only a dropped connection is noticed.
- Language of a read: the names of modules, what a fault's status says and the names
  of live values come from the core in the language of the read. When the language
  is changed, the window asks for the faults, the software and the values on screen
  to be worded again (`reword`): a module by its address, a status by its flags, a
  value by its number. The car is not read and the saved files stay as they were.
  While the car is being read or recorded the words wait: the core has one language
  at a time, so the window asks again when that read ends, one result at a time.
- Faults are listed by module, as the design system's `ScreenGreske` sets out: a row
  per module that opens and closes, modules with active faults first, then stored,
  then historic; modules without faults share one closed row, and a module that did
  not answer has a row of its own. A filter shows all faults or only the active ones;
  the choice is a setting. The saved files always hold everything. Under 760 px the
  table stacks.
- Analysis additions: a summary above the charts gives the number of marked
  deviations, in how many values, and the largest. The
  deviations are a list under the charts (beside them in the large view), each with
  its value, its seconds and its percent, and a click puts the cursor there. There is
  no row of figures over the charts: while the cursor is set, the names at the ends
  of the lines carry the figures there and a plate on the time axis the moment, in
  the analysis and in the live chart. The room for the names is as wide as the
  longest figure needs, so the charts keep their width. A value axis has
  three to five figures in round steps. The names of the values come from the core in
  the language asked for, so a change of language reads the open recording again;
  the commanded figure is called "Setpoint" in English. While choosing recordings,
  "Select all" and "Done" sit in the head of the
  list. In the Deleted tab Enter restores and Delete asks before erasing. A restored
  recording gets its own name back; only when that is taken it gets `-restored`, then
  `-restored-2`.
- The Analysis view lists the recordings in a pane beside the open one, as the design
  system's `ScreenAnaliza` sets out: grouped by day, newest first, with search and
  sort from 8 recordings on. A click or Enter opens a recording and analyses it; there
  is no separate button. Under 760 px the list and the open recording are two steps.
  `src/recordings.rs` lists the files with size, row count and duration. Rows and
  duration are read from the file once and kept, by name, size and change time, in
  `recordings.json` in the app's cache folder; that file holds no value from inside a
  recording. A figure that cannot be read is shown as a dash.
- "Move to Deleted" moves recordings to `Documents/Sonda/Deleted` and erases nothing.
  One recording moves without a question, and a notice offers Undo; several are
  confirmed in a dialog first. A file of a name already kept there goes beside it as
  `-2`, `-3` and so on. The recording being written cannot be moved or opened; the
  others can, also while a recording runs.
- The Deleted tab shows that folder while it holds any recording. Restore moves a
  file back; when its name is taken it becomes `<name>-restored.csv`, then
  `-restored-2` and so on, and nothing is replaced. "Delete permanently" is the only
  place where the app erases a recording: one named file in `Deleted`, after a dialog.
  The app never empties that folder by itself.
- Every one of these commands takes only a plain recording name, never a path, and
  acts only on a plain file (not a link) in the output folder or its `Deleted`
  folder. "Open folder" and "Show in folder" start the system's file manager (`open`,
  `explorer` or `xdg-open`) on a path the app itself built.
- A row of the list is drawn by the browser only when it is near the screen
  (`content-visibility`), which is how a long list stays light.

The pictures in `README.md` are in `docs/screenshots`, one light and one dark per
view, 2400 pixels wide and shown at 800, and one chart saved as a picture. They show
made-up data only, never a real car. Retake them when a pictured view changes.

## Invariants

- Nothing that changes the car is ever sent: no clearing, coding, programming,
  actuator control or security access.
- No network connection other than to the car on the local link.
- No user data in the repository: no VIN, no recordings, no reports.
- The simulated car's data is made up and is marked as simulation in every output.

## Conventions

- Everything committed is in English: code, comments, documents, commit messages.
  Croatian appears only as interface strings.
- Line length up to 100 characters (`rustfmt.toml`). Exceptions: `ui/strings.js`, where
  one interface sentence stays on one line, the security policy string in
  `tauri.conf.json`, which JSON cannot wrap, and `ui/tokens.css` and
  `ui/components.css`, which are copied from the design system, and the files in
  `ui/vendor`, which are copied from their packages.
- Function length up to 60 lines, cognitive complexity up to 15 (`clippy.toml`).
- Nesting up to 3 levels of control flow inside a function. Clippy counts the `impl`
  and `fn` blocks too, so its threshold is 5.
- Comments are short and say why, not what.
- Output files: `faults_*.json`, `faults_*.txt`, `versions_*.json`, `drive_*.csv`,
  `chart_*.png`, `sweep_*.csv`, `compare_*.csv`, `software_changes_*.csv`, with `SIM_`
  in the name for simulated
  data. Field and column names are English.

## Dependencies

Each one needs explicit approval before it is added.
`serialport` is under MPL-2.0, used unchanged and without its `libudev` feature.

| Crate | Used by | Why |
|---|---|---|
| serde_json | core, cli | JSON reports |
| tauri-plugin-dialog | app | the system's folder dialog for "Save as…", from Rust only |
| chrono | core | local timestamps |
| socket2 | core | bind sockets to the cable's interface, UDP broadcast |
| if-addrs | core | list local network interfaces |
| flate2 | core | read the compressed table of fault descriptions |
| serialport | core | open an OBD adapter's serial device on every system |
| clap | cli | command line arguments |
| ctrlc | cli | stop a recording cleanly |
| tauri, tauri-build | app | the window and the bridge between it and Rust |
| serde | app | read the settings the window sends |

The window has one JavaScript library, copied into `ui/vendor` so the app needs no
network: uPlot 1.6.32 (MIT, licence in `ui/vendor/uPlot.LICENSE`), from the npm
package `uplot`, whose registry checksum was verified. SHA-256 of the copied files:
`uPlot.iife.min.js` `19c8d4c6ad88929a79f4ae49d6f7161566dfd0ba3d15cc495e974f787eb78f1f`,
`uPlot.min.css` `df630c6a8d6f8eeaff264b50f73ce5b114f646ffd9a0bb74f049b0a00135fa04`.
To update it, replace both files from a newer package and update this paragraph.

Status: the first six approved by the owner on 2026-12-22. The app's three were added
when the owner asked for the Tauri app the same day.

## Known gaps

- DoIP is not confirmed on a real car.
- The OBD adapter link was written from the adapter's datasheet and public
  descriptions of BMW's addressing and tested against a made-up adapter only. It
  was not tried on a real adapter or a car, and neither was the window's way to
  it. Whether a G-series car answers for
  every module on the OBD connector's CAN pins is not known, and neither is
  whether its modules take the short frames the adapter is set to send. Cheap
  clones are reported to lack commands. Every request through it takes about as
  long as its wait for an answer, so a search for modules takes minutes and a
  recording will be slow. A Bluetooth LE adapter is not a serial device and
  cannot be used. The Windows side was built but never run, and the app's
  window has no setting for an adapter.
- Installers were built on GitHub for Windows only so far, and that installer was
  not installed or started by anyone.
- A car with no module at the engine address would have every read called incomplete.
  Whether any F- or G-series car is like that was not checked.
- The programming date layout was not compared against ISTA.
- The app offers 1, 5 or 10 rows per second for a recording; the command line takes
  any rate from 0.1 to 50. The one car it was tried on, a 2019 G20 320d, answered
  about 4.6 rows per second with all values read, whatever rate was asked for.
  A running recording in the app says so when, over its last ten seconds with rows,
  the car answers under 80 % of the rate asked for, and that the power estimate will
  be missing when it is under 3.5 rows per second. The command line does not.
- A recording can be made dense in the app's settings: manifold pressure, engine
  speed, road speed, air flow, the pedal, demanded and actual torque and rail and
  boost pressure are then read on every row and each other value on every tenth,
  taking turns, so the car answers more rows per second. The file keeps the same
  columns. The analysis then sees the other values (EGR, turbo vanes) too rarely to
  mark a deviation shorter than a few seconds. Not tried on a real car
  yet, and the command line has no such option.
- On that car the engine module gives only the actual boost and rail pressure through
  the OBD values, not the commanded ones. A recording of it can be compared against
  commanded for EGR only, and the analysis says so.
- Only macOS is kept awake while recording. On other systems the user is told to turn
  sleep off. A closed lid puts a laptop to sleep on every system.
- The app was built and started on macOS only. On 2026-12-22 its window read a real
  car there: connection check, faults, software of all modules, live values and a
  recording. Changes since are checked in a browser with simulated data. Windows,
  Linux, iOS and Android builds were not tried. Mobile builds need the Tauri CLI,
  Xcode and Android Studio.
- The window's scripts are tested only where they touch no page: settings, number
  format, the texts of both languages and the chart's deviation data. What is drawn
  and how the views change is checked by hand.
- The power estimate does not know the slope of the road or the wind, and uses one
  typical air resistance, rolling resistance and tyre size for every car. Checked
  against one real drive only. It needs rows closer than about 0.3 s, so a recording at
  1 row per second gives none. The car does not give its mass or engine power. They come
  from the table of known cars or are typed by the user. The table has no mass yet, and
  of cars sold only in Europe just one type. Only the app shows the estimate; the
  command line does not.
- The adapter step lists every interface with a 169.254.x.x address. It cannot tell
  whether the cable is plugged in: the adapter library reports no link state, and a
  system may keep such an address on an unplugged adapter.
- Of the composite diesel values only the actual boost pressure (0x70) is confirmed
  on a real car, against the car's own barometer at idle. Confirmation is kept per
  field, so a reply that also carries a field never seen from a car is not confirmed.
  EGR, rail pressure, exhaust temperatures and DPF pressure gave plausible figures
  there, with nothing independent to compare them to, so they stay marked as not
  confirmed.
