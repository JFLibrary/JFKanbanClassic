// view -- the live part of a document, in the order the user sees

use alloc::collections::BTreeMap;
use alloc::vec::Vec;

use super::doc::{Document, Entity, field};
use super::guid::Guid;

// live entities by age
fn live(list: &[Entity]) -> Vec<&Entity> {
    let mut v: Vec<&Entity> = list.iter().filter(|e| e.deleted.is_none()).collect();
    v.sort_by_key(|e| (e.created, e.id));
    v
}

pub fn groups(d: &Document) -> Vec<&Entity> {
    live(&d.groups)
}

pub fn boards(d: &Document) -> Vec<&Entity> {
    live(&d.boards)
}

/// a board that is not deleted
pub fn board(d: &Document, id: Guid) -> Option<&Entity> {
    d.board(id).filter(|b| b.deleted.is_none())
}

/// the group of a board.  A deleted group is only a deleted label, never a deleted board: a
/// board assigned to one counts as ungrouped, also when the assignment came later
pub fn board_group(d: &Document, board: &Entity) -> Option<Guid> {
    board.guid(field::GROUP_ID).filter(|id| d.groups.iter().any(|g| g.id == *id && g.deleted.is_none()))
}

/// the boards of a group (None: those without one)
pub fn boards_in_group(d: &Document, group: Option<Guid>) -> Vec<&Entity> {
    boards(d).into_iter().filter(|b| board_group(d, b) == group).collect()
}

pub fn columns(d: &Document, board_id: Guid) -> Vec<&Entity> {
    match board(d, board_id) {
        Some(b) => ordered(d.columns.iter().filter(|c| c.board == board_id && c.deleted.is_none()), &b.guids(field::ORDER)),
        None => Vec::new(),
    }
}

pub fn tasks(d: &Document, column: Guid) -> Vec<&Entity> {
    let Some(c) = d.column(column).filter(|c| c.deleted.is_none() && board(d, c.board).is_some()) else { return Vec::new() };
    let of = |t: &&Entity| t.board == c.board && t.deleted.is_none() && t.guid(field::COLUMN_ID) == Some(column);
    ordered(d.tasks.iter().filter(of), &c.guids(field::ORDER))
}

/// the tasks of every column of every board
pub fn all_tasks(d: &Document) -> Vec<&Entity> {
    boards(d).iter().flat_map(|b| board_tasks(d, b.id)).collect()
}

pub fn board_tasks(d: &Document, board: Guid) -> Vec<&Entity> {
    columns(d, board).iter().flat_map(|c| tasks(d, c.id)).collect()
}

/// a task that is shown somewhere
pub fn task(d: &Document, id: Guid) -> Option<&Entity> {
    let t = d.task(id).filter(|t| t.deleted.is_none())?;
    let c = d.column(t.guid(field::COLUMN_ID)?).filter(|c| c.deleted.is_none() && c.board == t.board)?;
    board(d, c.board)?;
    Some(t)
}

// the entries in the order of the list, the others (created elsewhere meanwhile) after them by age
fn ordered<'a>(items: impl Iterator<Item = &'a Entity>, order: &[Guid]) -> Vec<&'a Entity> {
    let at: BTreeMap<Guid, usize> = order.iter().enumerate().rev().map(|(k, id)| (*id, k)).collect(); // (the first place counts)
    let mut v: Vec<(usize, &Entity)> = items.map(|e| (at.get(&e.id).copied().unwrap_or(usize::MAX), e)).collect();
    v.sort_by_key(|(k, e)| (*k, e.created, e.id));
    v.into_iter().map(|(_, e)| e).collect()
}
