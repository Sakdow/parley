# Performance

The targets are in [product.md](product.md#targets). This page says how to measure each one.

| Target | How to measure it |
|---|---|
| A frame | `./dev bench`, on a release build. In the app, Ctrl Shift P shows the time of each frame |
| The start of the app | `./dev startup [runs]` opens the app many times and gives the time of each step. `./dev bench` measures the part of the window |
| A typed letter, a change of thread | `./dev bench`, with a thread of 1,000 turns and 10,000 steps |
| Memory | Settings, part Memory. The log has the same numbers each minute |
| Disk | Settings, part Engine |

## A frame

The budget is 6.9 ms, for 144 Hz, whatever the screen of the computer is. The speed tests open the screens with the
most rows and fail when one frame is over the budget. They are only true for a release build.

## The start

Each start writes the time of each step in the log and in the timings: the load of the program, the display, the fonts,
the window, the first frame and the first data of the engine. `./dev startup` repeats the start and prints the median.

`./dev bench` is a step of the gate, and it opens no window on the screen. So it measures only the part of the start
that the window does: the fonts, the design system, the views and the frames of the first page, without a display. The
budget of this part is in `crates/window/tests/speed/start.rs`.

## Memory

The part Memory of the settings shows each program of the app, with its memory now, its peak and its limit:

- the window process, which holds all the windows,
- the engine,
- each program that the engine started: Claude Code for each thread, the language servers, the terminals, the tests and
  the debuggers. Each one includes the commands that it started.

For the window and the engine, a second line gives the kinds of memory:

| Kind | Content |
|---|---|
| Data | What the program made: texts, lists, caches. It also has what the program freed and the allocator kept |
| Display | The buffers of the graphics card and of the screen |
| Code | The program and its libraries |
| Files | The other files in memory |

On Linux, the kernel gives these numbers. A process reads its parts in `/proc/self/smaps`. A part that other processes
share counts for its share only. A graphics chip in the processor keeps its buffers in the memory of the computer, outside
these parts. Its driver gives their size in `/proc/self/fdinfo`, and the line « Display » includes it. The engine reads the group of each program that it started in `/sys/fs/cgroup`. On the
other systems, the part shows less.

The window and the engine also check their memory each minute. If a process stays over its limit, or if it rises
and never goes back down, the app reports an error. The maintainer then studies what the process keeps. The settings
`memory.*` in [configuration.md](configuration.md) give the limits.

`./dev bench` also opens a thread of 1,000 turns and scrolls to its first turn. The test fails when the window keeps
more memory for it than its budget.

Each minute, the window and the engine write a line with the target `memory` in their log. The engine also writes one
line for the whole app. To compare two builds, do the same work with each one, then compare these lines in `./dev logs`.
