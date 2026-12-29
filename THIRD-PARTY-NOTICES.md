# Third-party notices

This edition is based on [Kanban Tasker / KanbanBoardUWP](https://github.com/hjo12/kanban-tasker-uwp) by
Hunter Johnson and on its rework [Kanban Tasker SoloSync](https://github.com/Graphsto/Kanban-Tasker-Solosync)
by Graphsto. Their notices and the complete MIT license are in [LICENSE](LICENSE). Attribution does not
imply endorsement by the original author.

| Part | Source | License |
| --- | --- | --- |
| The logo (`assets/logo.png`, `res/`) and the texts in `locales/ui.tsv` | Kanban Tasker SoloSync | MIT |
| JFLib (`jflib` and the crates below it) | [JFLibrary/JFLib](https://github.com/JFLibrary/JFLib) | MIT or Apache-2.0 |
| The interface font, a subset of Selawik called "JFLib Sans" | Microsoft, through JFLib | SIL Open Font License 1.1 |
| The interface icons and further parts of JFLib | see JFLib's [THIRD_PARTY_NOTICES.md](https://github.com/JFLibrary/JFLib/blob/main/THIRD_PARTY_NOTICES.md) | their own terms |

`cargo jflib package` puts the license texts of every crate, font and icon in the program into the
packages (`licenses/`). Keep that folder with the program.
