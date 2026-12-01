# Changelog

## [Unreleased]

### Added

- [Editor] Added pinch-to-zoom on trackpads for the timeline

### Changed

- [Editor] Redesigned tab styling for docked panels and floating windows
- [Editor] Replaced the timeline's background spectrogram with a waveform, shown by default and toggleable in Timeline Settings
- [Editor] Moved timeline creation and removal from Timeline Settings to buttons shown on either side of a timeline's label on hover. New timelines are inserted to its right after choosing a type and whether to follow the selected line or show a fixed line. An empty panel now shows a prompt to create the first timeline
- [Core] Event tracks now have default values (0 for X, Y, rotation, and opacity; 10 for speed) when empty or before their first event
  - New lines (including the initial line in new charts) now come with only an opaque opacity event, leaving the other tracks at their defaults
  - Exporting to the official or RPE format fills in these initial defaults automatically
- [Editor] Create Line from Selected Line State now only adds initial events for tracks whose current value differs from the default; placing an event with no preceding event uses the track's default as its start value, and the event timeline playhead now shows default values when empty or before the first event
- [Editor] Changed the default preview aspect ratio from Free to 4:3
- [Editor] Changed the interface font from MiSans to Noto Sans CJK
  - Han characters use the regional glyph forms of the interface language
  - Changed the control height from 18 to 20
- [Core] Non-English characters in the song name and level on the game screen now use Noto Sans CJK
- [Editor] Zooming the timeline by scrolling with Ctrl (Command on macOS) held now scales with the scroll amount instead of using a fixed step
- [Editor] Failed actions now show a notification with the reason, and errors in a panel are shown inside the panel

### Fixed

- [Editor] Fixed resource packs without a name showing as "Phichain Default" in the resource pack list; they now show their folder or archive name
- [Core] Fixed line length and thickness not matching vanilla Phigros
- [Editor] Fixed transition speed events incorrectly showing the unsupported easing selector, easing parameters, and curve editor
- [Editor] Fixed duplicate borders and mismatched corners where docked panels meet
- [Editor] Fixed inconsistent timeline backgrounds between docked panels and floating windows; both now use black
- [Editor] Fixed music continuing to play while the editor is paused when scrolling the timeline right as playback starts with Pause when Scroll enabled
- [Core] Fixed lines staying stuck in their previous state when moving before a track's first event or deleting all events on a track
- [Core] Project music and illustration filenames and extensions are now matched case-insensitively, so files such as `music.MP3` and `illustration.JPG` load correctly
- [Editor] Fixed Korean and some symbols (such as ł, ≒, and ✗) showing as boxes in the interface
- [Core] Fixed Korean and some symbols showing as boxes in the song name and level on the game screen
- [Editor] Fixed text fields, dropdowns, and buttons on the same row being vertically misaligned
- [Editor] Fixed the rest of a trackpad momentum scroll on the timeline turning into zoom when Ctrl (Command on macOS) is pressed during it
- [Editor] Fixed the speed of holding Forward or Backward depending on the frame rate
- [Editor] Fixed the timeline not moving right away when scrolling back immediately after scrolling past the start or end of the song while paused with Timeline Smooth Seeking enabled
- [Editor] Fixed time continuing to move backward after changing the time or beat in the top bar right after scrolling the timeline backward while paused with Timeline Smooth Seeking enabled
- [Editor] Fixed the display falling behind the music after the editor stalls (a single frame longer than 0.25 seconds) until the playback position is changed
- [Editor] Fixed a project starting to play right away when opened after closing another project during playback

## [v1.0.0-beta.8] - 2026-11-08

### Added

- [Editor] Added a History window that lists every edit, marks where you last saved, and lets you jump back to any point
- [Editor] Pending Holds, events, and Curve Note Tracks now highlight their timeline and show the available actions and hotkeys at the bottom
- [Editor] Curve Note Tracks can now be copied, cut, and pasted, and their start and end notes come along with them

### Changed

- [Core] Bumped the chart format to version `7`, which gives every object in a chart a persistent ID
- [Core] Events of the same kind on the same line can no longer overlap or have zero length. Events that break this rule are adjusted automatically when a chart is read or imported from the official or RPE format
- [Converter] Phichain charts in older formats are now upgraded automatically when used as input
- [Editor] Redesigned the event timeline
  - Events now show a curve of how their value changes
  - The line's current X, Y, rotation, opacity, and speed are shown on the playhead
  - Values are more compact, rounded to at most two decimal places, and no longer overlap each other
- [Editor] Timelines now label whole beats only, and hovering highlights the beat line under the cursor and shows its full beat
- [Editor] Edits and placements that would make events overlap or have zero length are no longer allowed
- [Editor] Renaming lines and editing Curve Note Track properties can now be undone and redone
- [Editor] Only one Hold, event, or Curve Note Track can be pending at a time. Starting another one, or switching the timeline to a different line, cancels the pending one and tells you why
- [Editor] While something is pending, undoing, redoing, or jumping to a point in the History window cancels it first
- [Editor] When placing an event, the hotkey you finish with now decides its type: Place Transition Event creates a transition event, and Place Constant Event creates a constant event
- [Editor] New BPM points are now added at the playhead and inherit the current BPM
- [Editor] In the BPM List, a BPM point's beat can no longer be moved past its neighbors
- [Editor] New lines now default to an opacity of 255 (fully opaque) instead of 0 (fully transparent)

### Performance

- [Core] Improved playback performance on charts with many events and notes
- [Editor] Improved timeline performance on charts with many notes and events

### Fixed

- [Editor] Fixed being able to create a Curve Note Track whose start and end are the same note
- [Editor] Fixed a Hold briefly appearing too long when you start placing it
- [Editor] Fixed a possible crash when pressing `Esc` to cancel a pending Hold or event
- [Editor] Fixed translucent elements on the timeline (pending objects, the selection box, and grid lines) rendering incorrectly
- [Editor] Fixed Curve Note Tracks not coming back when undoing the deletion of their start or end note
