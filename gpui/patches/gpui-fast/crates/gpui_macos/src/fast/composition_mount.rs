//! Mounting a changed composition order without taking the views that keep
//! their place out of the window.
//!
//! AppKit forgets a view's mouse tracking when the view leaves its window: a
//! drag pressed in a webview page stops reaching the page, its later drags
//! and its release going nowhere, so the page's drag never ends. Detaching
//! every surface's view to mount them all again in order did that whenever
//! any surface came or went, such as a page built ahead in the same window
//! while a table border in another page was being dragged. Now only the
//! views that must move are taken out: the fewest views the composition
//! mounted before, then the fewest new ones.

/// Where a view goes among its parent's subviews, which AppKit keeps bottom
/// to top.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Place {
    /// Above every subview (`addSubview:`).
    Top,
    /// Directly under this subview (`addSubview:positioned:relativeTo:`).
    Below(usize),
}

/// A view to mount under `parent` at `place`; a view already under a parent
/// is taken out of it first, as AppKit does.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Insertion {
    pub(super) view: usize,
    pub(super) parent: usize,
    pub(super) place: Place,
}

/// The insertions, in the order to make them, that put `order`'s views (each
/// with its parent, bottom to top) under their parents in that order, given
/// `subviews`, a parent's subviews as they stand, bottom to top, and
/// `mounted`, the views of the order mounted last time.
///
/// The views left where they stand are, under each parent, the most views
/// of `mounted` whose order is already `order`'s, and with them the most new
/// ones: a new surface's view is put on top of its parent when it is made
/// (`create_native_surface`), above the overlay surface it belongs under,
/// and it is that view that moves, not the ones beside it.
///
/// Subviews that are not in `order` (a page's own view inside its surface's,
/// a surface that left and whose owner has yet to remove it) stay where they
/// are and are no neighbour to place against.
pub(super) fn plan(
    order: &[(usize, usize)],
    mounted: &[usize],
    mut subviews: impl FnMut(usize) -> Vec<usize>,
) -> Vec<Insertion> {
    let mut parents = Vec::new();
    for &(_, parent) in order {
        if !parents.contains(&parent) {
            parents.push(parent);
        }
    }
    let mut insertions = Vec::new();
    for parent in parents {
        let wanted = order
            .iter()
            .filter(|(_, of)| *of == parent)
            .map(|(view, _)| *view)
            .collect::<Vec<_>>();
        let standing = subviews(parent)
            .into_iter()
            .filter_map(|view| Some((view, wanted.iter().position(|w| *w == view)?)))
            .collect::<Vec<_>>();
        let kept = in_order(&standing, |view| mounted.contains(&view));
        // From the top down, each view that is not kept goes directly under
        // the view after it in the order, which is in place by then; the last
        // one goes on top, as mounting everything in order put it.
        let mut above = None;
        for &view in wanted.iter().rev() {
            if !kept.contains(&view) {
                insertions.push(Insertion {
                    view,
                    parent,
                    place: above.map_or(Place::Top, Place::Below),
                });
            }
            above = Some(view);
        }
    }
    insertions
}

/// Of `standing`'s views (bottom to top, each with its place in the order),
/// those whose places rise from bottom to top that hold the most views
/// `known` names, and then the most others.
fn in_order(standing: &[(usize, usize)], known: impl Fn(usize) -> bool) -> Vec<usize> {
    // Each view's best chain ending at it: its score (known views, others)
    // and the view under it in the chain.
    let mut best: Vec<((usize, usize), Option<usize>)> = Vec::with_capacity(standing.len());
    for (index, &(view, place)) in standing.iter().enumerate() {
        let own = if known(view) { (1, 0) } else { (0, 1) };
        let mut chain = (own, None);
        for (under, &(_, under_place)) in standing[..index].iter().enumerate() {
            let (score, _) = best[under];
            let score = (score.0 + own.0, score.1 + own.1);
            if under_place < place && score > chain.0 {
                chain = (score, Some(under));
            }
        }
        best.push(chain);
    }
    let mut at = (0..best.len()).max_by_key(|index| best[*index].0);
    let mut kept = Vec::new();
    while let Some(index) = at {
        kept.push(standing[index].0);
        at = best[index].1;
    }
    kept
}

#[cfg(test)]
mod tests {
    use super::{Insertion, Place, plan};

    /// Two parents, as the window's view and a native surface's view holding
    /// child surfaces are.
    const PARENTS: [usize; 2] = [100, 200];
    /// A subview no surface owns, such as a page's own view inside its
    /// surface's view.
    const LOOSE: usize = 50;

    /// Each parent's subviews, bottom to top, under AppKit's rules: a view is
    /// under one parent at most, and mounting it takes it from the last.
    #[derive(Clone, Debug)]
    struct Views(Vec<(usize, Vec<usize>)>);

    impl Views {
        fn of(&self, parent: usize) -> Vec<usize> {
            self.0
                .iter()
                .find(|(of, _)| *of == parent)
                .map(|(_, views)| views.clone())
                .unwrap_or_default()
        }

        fn mount(&mut self, insertion: Insertion) {
            for (_, views) in &mut self.0 {
                views.retain(|standing| *standing != insertion.view);
            }
            let views = &mut self
                .0
                .iter_mut()
                .find(|(of, _)| *of == insertion.parent)
                .expect("a parent of the window")
                .1;
            match insertion.place {
                Place::Top => views.push(insertion.view),
                Place::Below(above) => {
                    let at = views
                        .iter()
                        .position(|view| *view == above)
                        .expect("the view to go under is mounted");
                    views.insert(at, insertion.view);
                }
            }
        }
    }

    /// Every way to put `items` under the two parents, each parent's views
    /// in every order, with some items under neither.
    fn arrangements(items: &[usize]) -> Vec<Views> {
        let mut all = Vec::new();
        for placed in subsets(items) {
            for sequence in permutations(&placed) {
                for cut in 0..=sequence.len() {
                    all.push(Views(vec![
                        (PARENTS[0], sequence[..cut].to_vec()),
                        (PARENTS[1], sequence[cut..].to_vec()),
                    ]));
                }
            }
        }
        all
    }

    /// Every composition order of some of `views`, each view under either
    /// parent.
    fn orders(views: &[usize]) -> Vec<Vec<(usize, usize)>> {
        let mut all = Vec::new();
        for chosen in subsets(views) {
            for sequence in permutations(&chosen) {
                for parents in 0..1usize << sequence.len() {
                    all.push(
                        sequence
                            .iter()
                            .enumerate()
                            .map(|(index, view)| (*view, PARENTS[(parents >> index) & 1]))
                            .collect(),
                    );
                }
            }
        }
        all
    }

    fn subsets(items: &[usize]) -> Vec<Vec<usize>> {
        (0..1usize << items.len())
            .map(|mask| {
                (0..items.len())
                    .filter(|index| mask >> index & 1 == 1)
                    .map(|index| items[index])
                    .collect()
            })
            .collect()
    }

    fn permutations(items: &[usize]) -> Vec<Vec<usize>> {
        if items.is_empty() {
            return vec![Vec::new()];
        }
        let mut all = Vec::new();
        for (index, first) in items.iter().enumerate() {
            let mut rest = items.to_vec();
            rest.remove(index);
            for mut tail in permutations(&rest) {
                tail.insert(0, *first);
                all.push(tail);
            }
        }
        all
    }

    /// The most views of `mounted`, then the most others, that `parent` can
    /// leave where they stand: of every set of its standing views the order
    /// wants under it, one standing bottom to top in the order's order.
    fn most_kept(
        order: &[(usize, usize)],
        mounted: &[usize],
        parent: usize,
        before: &Views,
    ) -> (usize, usize) {
        let wanted = order
            .iter()
            .filter(|(_, of)| *of == parent)
            .map(|(view, _)| *view)
            .collect::<Vec<_>>();
        let standing = before
            .of(parent)
            .into_iter()
            .filter(|view| wanted.contains(view))
            .collect::<Vec<_>>();
        subsets(&standing)
            .into_iter()
            .filter(|kept| {
                let places = kept
                    .iter()
                    .map(|view| wanted.iter().position(|w| w == view))
                    .collect::<Vec<_>>();
                places.windows(2).all(|pair| pair[0] < pair[1])
            })
            .map(|kept| score(&kept, mounted))
            .max()
            .unwrap_or_default()
    }

    fn score(views: &[usize], mounted: &[usize]) -> (usize, usize) {
        let known = views.iter().filter(|view| mounted.contains(view)).count();
        (known, views.len() - known)
    }

    /// The rule: once mounted, the views under each parent stand in the
    /// composition's order, and the views left where they stood are the most
    /// that could be, the views mounted last time counting before any number
    /// of new ones. Checked for every arrangement of four surface views and
    /// one loose view under two parents, against every composition order of
    /// the four and every set of the placed surface views mounted last time.
    #[test]
    fn every_order_mounts_moving_the_fewest_views() {
        let surfaces = [1, 2, 3, 4];
        let mut items = surfaces.to_vec();
        items.push(LOOSE);
        let (arrangements, orders) = (arrangements(&items), orders(&surfaces));
        let mut cases = 0usize;
        for before in &arrangements {
            let placed = PARENTS
                .iter()
                .flat_map(|parent| before.of(*parent))
                .filter(|view| *view != LOOSE)
                .collect::<Vec<_>>();
            for mounted in subsets(&placed) {
                for order in &orders {
                    cases += 1;
                    let insertions = plan(order, &mounted, |parent| before.of(parent));
                    let mut after = before.clone();
                    for insertion in &insertions {
                        after.mount(*insertion);
                    }
                    let moved = |view: &usize| insertions.iter().any(|moved| moved.view == *view);
                    for parent in PARENTS {
                        let wanted = order
                            .iter()
                            .filter(|(_, of)| *of == parent)
                            .map(|(view, _)| *view)
                            .collect::<Vec<_>>();
                        let in_place = after
                            .of(parent)
                            .into_iter()
                            .filter(|view| wanted.contains(view))
                            .collect::<Vec<_>>();
                        assert_eq!(in_place, wanted, "{before:?} to {order:?}: {insertions:?}");
                        let left = before
                            .of(parent)
                            .into_iter()
                            .filter(|view| wanted.contains(view) && !moved(view))
                            .collect::<Vec<_>>();
                        assert_eq!(
                            score(&left, &mounted),
                            most_kept(order, &mounted, parent, before),
                            "{before:?} to {order:?}, mounted {mounted:?}: {insertions:?}"
                        );
                        // A view no surface owns keeps its place among the
                        // views that did not move.
                        let unmoved = |views: Vec<usize>| {
                            views
                                .into_iter()
                                .filter(|view| !moved(view))
                                .collect::<Vec<_>>()
                        };
                        assert_eq!(
                            unmoved(after.of(parent)),
                            unmoved(before.of(parent)),
                            "{before:?} to {order:?}: {insertions:?}"
                        );
                    }
                }
            }
        }
        // 633 orders of up to four surfaces, each under either parent, for
        // each of 18,835 pairs of an arrangement of the five views under two
        // parents and a set of its placed surface views.
        assert_eq!(cases, 633 * 18_835);
    }
}
