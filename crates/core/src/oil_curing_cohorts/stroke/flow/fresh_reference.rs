//! Exact pre-scratch allocation reference, test-only.
use super::*;
#[derive(Default)]
struct ReferenceCellBefore {
    cell: u32,
    parts: Vec<Fragment>,
    eligible: u32,
    height: u32,
    writable: bool,
}
pub(in crate::oil_curing_cohorts::stroke) fn advect_fresh_reference(
    stage: &mut Stage<'_>,
    brush: &Brush,
    p: Pulse<'_>,
    motion: Motion,
    rates: Rates,
    receipt: &mut FlowReceipt,
    _scratch: &mut FlowScratch,
) -> Result<(), Error> {
    if !valid_motion(motion) {
        return Err(Error::Amount);
    }
    if rates.mobility == 0 || rates.viscosity == ONE || (rates.drag == 0 && rates.leveling == 0) {
        return Ok(());
    }
    if rates.leveling == 0 && motion == Motion::default() {
        return Ok(());
    }
    let (x, y, w, h) = p.rect.xywh();
    let (wu, hu) = (w as usize, h as usize);
    let canvas_w = stage.original.owner.extent().size().0;
    let n = p.rect.pixels();
    let mut field = Vec::with_capacity(n);
    // Original data for every writable donor and receiver in this closed ROI.
    // A zero-contact cell may receive flow; explicit leveling may donate
    // within this same writable ROI, as in existing unbound transport.
    for (i, &allowed) in p.writable.iter().enumerate() {
        let cell = (y + i as u32 / w) * canvas_w + x + i as u32 % w;
        if !allowed {
            field.push(ReferenceCellBefore { cell, ..ReferenceCellBefore::default() });
            continue;
        }
        let parts = stage.load(cell)?.clone();
        let mut eligible = 0u64;
        let mut height = 0u32;
        for f in &parts {
            eligible += brush.cohort_offer(f)?;
            height += f.height();
        }
        if height > CELL_CAP || eligible > u64::from(height) {
            return Err(Error::Custody);
        }
        field.push(ReferenceCellBefore { cell, parts, eligible: eligible as u32, height, writable: true });
    }

    // Face requests from original source/recipient geometry only. Aging
    // offers cap the combined outgoing amount across all faces; directional
    // drag and height-driven leveling cannot each spend the same stock.
    let mut flux = vec![[0u32; 4]; n];
    for (i, (src, out)) in field.iter().zip(&mut flux).enumerate() {
        if !src.writable || src.eligible == 0 {
            continue;
        }
        let cap = rates.wet_response(src.eligible);
        if cap == 0 {
            continue;
        }
        let touch = p.touch.get(i).copied().ok_or(Error::Custody)?;
        let drag = scale(scale(cap, rates.drag), touch);
        let mut wanted = [0u32; 4];
        for (d, offer) in wanted.iter_mut().enumerate() {
            let Some(j) = neighbor(i, wu, hu, d) else {
                continue;
            };
            let dest = field.get(j).ok_or(Error::Custody)?;
            if !dest.writable {
                continue;
            }
            let slope = src.height.saturating_sub(dest.height);
            let level = scale(rates.wet_response(slope), rates.leveling) / 4;
            let direction = directional(motion, d);
            let directed = scale(drag, direction);
            *offer = rates.flow_offer(directed + level, slope, touch, direction).min(CELL_CAP - dest.height);
        }
        *out = allocate_faces(wanted, cap);
    }
    // Simultaneous convergent capacity: each receiver can admit only its
    // ORIGINAL vacant volume. Outgoing flux cannot lend it extra headroom.
    for (i, dest) in field.iter().enumerate() {
        if !dest.writable {
            continue;
        }
        let mut incoming = [0u32; 4];
        for (d, q) in incoming.iter_mut().enumerate() {
            if let Some(j) = neighbor(i, wu, hu, d) {
                *q = flux.get(j).and_then(|a| a.get((d + 2) % 4)).copied().ok_or(Error::Custody)?;
            }
        }
        let accepted = allocate_faces(incoming, CELL_CAP - dest.height);
        for (d, q) in accepted.into_iter().enumerate() {
            if let Some(j) = neighbor(i, wu, hu, d) {
                *flux.get_mut(j).and_then(|a| a.get_mut((d + 2) % 4)).ok_or(Error::Custody)? = q;
            }
        }
    }

    if flux.iter().all(|a| *a == [0; 4]) {
        return Ok(());
    }
    let mut arrivals = vec![Vec::<Fragment>::new(); n];
    // Source rows in 'field' still contain ONLY original stationary material.
    // Incoming lots are staged separately. No face can send an earlier
    // arriving lot onwards within the same actual dab.
    for (i, (src, out)) in field.iter_mut().zip(flux).enumerate() {
        if !src.writable || out == [0; 4] {
            continue;
        }
        let mut eligible = src.parts.iter().map(|f| brush.cohort_offer(f)).collect::<Result<Vec<_>, _>>()?;
        if out.into_iter().sum::<u32>() > src.eligible {
            return Err(Error::Custody);
        }
        for (d, wanted) in out.into_iter().enumerate() {
            if wanted == 0 {
                continue;
            }
            let j = neighbor(i, wu, hu, d).ok_or(Error::Custody)?;
            let cell = (y + j as u32 / w) * canvas_w + x + j as u32 % w;
            let dst = arrivals.get_mut(j).ok_or(Error::Custody)?;
            let sum = eligible.iter().sum::<u64>();
            if u64::from(wanted) > sum {
                return Err(Error::Custody);
            }
            let (mut prefix, mut prior) = (0u64, 0u64);
            for (part, offer) in src.parts.iter_mut().zip(&mut eligible) {
                prefix += *offer;
                let q = share(u64::from(wanted), prefix, sum);
                let take = (q - prior) as u32;
                prior = q;
                if take == 0 {
                    continue;
                }
                let (amount, remain) = proportional(part.mobile, take)?;
                part.mobile = remain;
                *offer = offer.checked_sub(u64::from(take)).ok_or(Error::Custody)?;
                insert_mobile(dst, cell, part.cohort, amount)?;
                receipt.record(part.cohort, d, amount)?;
            }
            if prior != u64::from(wanted) {
                return Err(Error::Custody);
            }
            receipt.moved += u64::from(wanted);
            receipt.edges += 1;
        }
        src.parts.retain(|p| !p.empty());
    }
    // Merge all arrivals into remaining source rows only after every donor
    // has spent its original volume. Exact final four-cohort capacity: do
    // not drop one age to make convergent flux fit.
    let (mut old_rows, mut new_rows) = (0usize, 0usize);
    for (src, got) in field.iter_mut().zip(arrivals) {
        if !src.writable {
            if !got.is_empty() {
                return Err(Error::Custody);
            }
            continue;
        }
        for f in got {
            insert_mobile(&mut src.parts, src.cell, f.cohort, f.mobile)?;
        }
        let height = src.parts.iter().map(|f| f.height()).sum::<u32>();
        if height > CELL_CAP {
            return Err(Error::Capacity);
        }
        let old = stage.changed.get(&src.cell).ok_or(Error::Custody)?;
        old_rows += old.len();
        new_rows += src.parts.len();
        if *old != src.parts {
            mark(&mut stage.dirty, src.cell % canvas_w, src.cell / canvas_w);
        }
    }
    stage.rows = stage.rows.checked_sub(old_rows).and_then(|n| n.checked_add(new_rows)).ok_or(Error::Custody)?;
    if stage.rows > MAX_FRAGMENTS {
        return Err(Error::Limit);
    }
    for src in field.into_iter().filter(|s| s.writable) {
        stage.changed.insert(src.cell, src.parts);
    }
    Ok(())
}
