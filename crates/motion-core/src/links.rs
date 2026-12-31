//! Les clips liés : une vidéo et le son qu'on en a séparé, un titre et son bruitage. Choisir ou déplacer l'un
//! emporte les autres. Ce ne sont que des numéros : chaque clip garde sa place et ses réglages.

use crate::model::Project;
use std::collections::BTreeSet;

impl Project {
    /// Les clips liés à celui-ci, lui compris. Vide s'il est seul.
    pub fn linked(&self, id: u64) -> &[u64] {
        self.links.iter().find(|g| g.contains(&id)).map_or(&[], |g| g)
    }

    /// Lie ces clips entre eux, avec ceux auxquels ils l'étaient déjà.
    pub fn link(&mut self, ids: &[u64]) {
        let mut all = ids.to_vec();
        self.links.retain(|g| {
            let met = g.iter().any(|id| ids.contains(id));
            if met {
                all.extend(g);
            }
            !met
        });
        self.links.push(all);
        self.tidy_links();
    }

    /// Chacun de ces clips redevient seul. Les autres restent liés entre eux.
    pub fn unlink(&mut self, ids: &[u64]) {
        self.links.iter_mut().for_each(|g| g.retain(|id| !ids.contains(id)));
        self.tidy_links();
    }

    /// Lie entre elles les copies de clips liés.
    pub fn copy_links(&mut self, pairs: &[(u64, u64)]) {
        let new = |g: &Vec<u64>| g.iter().filter_map(|id| Some(pairs.iter().find(|p| p.0 == *id)?.1)).collect();
        let more: Vec<Vec<u64>> = self.links.iter().map(new).collect();
        self.links.extend(more);
        self.tidy_links();
    }

    /// Oublie les clips qui n'existent plus. Un clip n'est que dans un groupe, et un groupe en a au moins deux.
    pub fn tidy_links(&mut self) {
        self.tidy_series();
        if self.links.is_empty() {
            return;
        }
        let mut left: BTreeSet<u64> = self.every().into_iter().map(|l| l.id).chain(self.sounds.iter().map(|s| s.id)).collect();
        left.extend(self.captions.iter().flat_map(|t| t.items.iter().map(|c| c.id)));
        for g in &mut self.links {
            g.retain(|id| left.remove(id));
        }
        self.links.retain(|g| g.len() > 1);
    }
}

/// Des groupes qui ont maintenant un clip en commun n'en font qu'un.
pub(crate) fn merge_shared(all: &mut Vec<Vec<u64>>) {
    let mut out: Vec<Vec<u64>> = Vec::new();
    for mut g in std::mem::take(all) {
        while let Some(i) = out.iter().position(|o| o.iter().any(|id| g.contains(id))) {
            g.extend(out.remove(i));
        }
        g.sort_unstable();
        g.dedup();
        out.push(g);
    }
    *all = out;
}

#[cfg(test)]
mod tests {
    use crate::model::{Aspect, Kind, Layer, Project, ShapeKind, ShapeProps};

    fn project(n: usize) -> (Project, Vec<u64>) {
        let mut p = Project::blank(Aspect::Wide);
        let ids: Vec<u64> = (0..n).map(|_| p.new_id()).collect();
        for id in &ids {
            p.scenes[0].layers.push(Layer::new(*id, "a", Kind::Shape(ShapeProps::new(ShapeKind::Rect, 10.0, 10.0)), 0.0, 1.0));
        }
        (p, ids)
    }

    #[test]
    fn linked_clips_know_each_other_and_a_new_link_joins_the_old_ones() {
        let (mut p, i) = project(5);
        p.link(&[i[0], i[1]]);
        p.link(&[i[2], i[3]]);
        assert_eq!((p.linked(i[1]), p.linked(i[4])), (&[i[0], i[1]][..], &[][..]));
        p.link(&[i[1], i[4]]);
        assert_eq!((p.linked(i[0]).len(), p.linked(i[2]).len()), (3, 2));
        p.unlink(&[i[4]]);
        assert_eq!(p.linked(i[0]), [i[1], i[0]]);
        p.unlink(&[i[2]]);
        assert!(p.linked(i[3]).is_empty() && p.links.len() == 1);
    }

    #[test]
    fn a_link_is_saved_and_forgets_what_was_deleted() {
        let (mut p, i) = project(3);
        assert!(!p.to_json().unwrap().contains("links"));
        p.link(&i);
        let q = Project::from_json(&p.to_json().unwrap()).unwrap();
        assert!(q == p && q.linked(i[0]).len() == 3);
        p.scenes[0].layers.remove(0);
        p.tidy_links();
        assert_eq!(p.linked(i[1]), &i[1..]);
        p.scenes[0].layers.remove(0);
        p.tidy_links();
        assert!(p.links.is_empty() && p != q);
    }

    #[test]
    fn copies_are_linked_together_and_not_to_their_models() {
        let (mut p, i) = project(4);
        p.link(&i[..2]);
        p.copy_links(&[(i[0], i[2]), (i[1], i[3])]);
        assert_eq!((p.linked(i[0]), p.linked(i[3])), (&i[..2], &i[2..]));
    }
}
