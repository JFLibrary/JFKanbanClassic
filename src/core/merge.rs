// merge -- a pure, commutative, associative and idempotent union of two copies of a workspace

use alloc::vec::Vec;

use super::doc::{Document, Entity};
use super::{Error, Result};

pub fn merge(left: &Document, right: &Document) -> Result<Document> {
    if left.id != right.id {
        return Err(Error::data("These files belong to different workspaces or format versions."));
    }
    Ok(Document {
        id: left.id,
        groups: entities(&left.groups, &right.groups)?,
        boards: entities(&left.boards, &right.boards)?,
        columns: entities(&left.columns, &right.columns)?,
        tasks: entities(&left.tasks, &right.tasks)?,
    })
}

// both lists are sorted by id, and so is the result
fn entities(left: &[Entity], right: &[Entity]) -> Result<Vec<Entity>> {
    let mut out = Vec::with_capacity(left.len().max(right.len()));
    let (mut a, mut b) = (left.iter().peekable(), right.iter().peekable());
    loop {
        let e = match (a.peek(), b.peek()) {
            (Some(x), Some(y)) if x.id == y.id => {
                let e = entity(x, y)?;
                a.next();
                b.next();
                e
            }
            (Some(x), Some(y)) if x.id > y.id => {
                let e = (*y).clone();
                b.next();
                e
            }
            (Some(x), _) => {
                let e = (*x).clone();
                a.next();
                e
            }
            (None, Some(y)) => {
                let e = (*y).clone();
                b.next();
                e
            }
            (None, None) => return Ok(out),
        };
        out.push(e);
    }
}

fn entity(current: &Entity, incoming: &Entity) -> Result<Entity> {
    if current.board != incoming.board || current.created != incoming.created {
        return Err(Error::data("An entry has conflicting immutable identity information."));
    }
    let mut e = current.clone();
    e.deleted = e.deleted.max(incoming.deleted); // None is less than every tombstone
    for (k, v) in &incoming.fields {
        match e.fields.get(k) {
            Some(p) if v.stamp < p.stamp => {}
            Some(p) if v.stamp == p.stamp => {
                if v.value != p.value {
                    return Err(Error::data("Two different values have the same change identifier."));
                }
            }
            _ => {
                e.fields.insert(k, v.clone());
            }
        }
    }
    Ok(e)
}
