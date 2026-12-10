//! L'ordinamento di una parte dell'inventario (o di una cassa) fatto SOLO con clic sinistri normali,
//! gli stessi che faresti tu col mouse: cosi' funziona su qualsiasi server, anche senza mod.
//!
//! Qui non c'e' niente del gioco: le caselle sono numeri (`Cell`), e una piccola copia del
//! comportamento del clic sinistro vanilla (`click`) ci dice cosa succede a ogni clic. Il piano:
//! 1. **unire** le pile incomplete dello stesso oggetto (16 + 20 + 40 pietre -> 64 + 12);
//! 2. **mettere in ordine** con degli scambi: prendi la pila giusta, mettila al suo posto.
//! Alla fine i test rifanno tutti i clic e controllano che il risultato sia davvero ordinato.

use std::cmp::Ordering;

/// Una pila in una casella: che oggetto e' (`key`: stesso numero = si possono impilare insieme),
/// quanti ce ne sono e quanti ne stanno al massimo in una casella.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Cell {
    pub key: usize,
    pub count: u32,
    pub max: u32,
}

/// Il clic sinistro vanilla su una casella (`AbstractContainerMenu.doClick`, PICKUP), con
/// `hand` = la pila attaccata al cursore.
///
/// CONCETTO RUST - `match` su una COPPIA `(a, b)`: si controllano tutti i casi insieme, e il
/// compilatore si arrabbia se ne dimentichi uno.
pub fn click(slots: &mut [Option<Cell>], hand: &mut Option<Cell>, i: usize) {
    match (slots[i], *hand) {
        (None, None) => {}
        // Casella vuota: ci appoggi quello che hai in mano.
        (None, Some(h)) => {
            slots[i] = Some(h);
            *hand = None;
        }
        // Mano vuota: prendi tutta la pila.
        (Some(s), None) => {
            *hand = Some(s);
            slots[i] = None;
        }
        // Stesso oggetto: riempi la casella finche' c'e' posto, il resto resta in mano.
        (Some(mut s), Some(mut h)) if s.key == h.key => {
            let moved = h.count.min(s.max.saturating_sub(s.count));
            s.count += moved;
            h.count -= moved;
            slots[i] = Some(s);
            *hand = if h.count == 0 { None } else { Some(h) };
        }
        // Oggetti diversi: si scambiano.
        (Some(s), Some(h)) => {
            slots[i] = Some(h);
            *hand = Some(s);
        }
    }
}

/// I clic (indici nella lista `slots`) che mettono in ordine `slots` secondo `order`, partendo e
/// finendo con la mano vuota. `order` confronta due pile: chi viene prima.
pub fn plan(slots: &[Option<Cell>], order: impl Fn(&Cell, &Cell) -> Ordering) -> Vec<usize> {
    let mut now = slots.to_vec();
    let mut hand = None;
    let mut clicks = Vec::new();
    // CONCETTO RUST - una "closure" che si porta dietro (in prestito mutabile) lo stato: ogni
    // clic lo segniamo nel piano E lo facciamo sulla nostra copia, cosi' sappiamo sempre com'e'.
    let mut press = |now: &mut Vec<Option<Cell>>, hand: &mut Option<Cell>, i: usize| {
        click(now, hand, i);
        clicks.push(i);
    };

    // 1. Unire: finche' un oggetto ha due o piu' pile incomplete, versa l'ultima nelle prime.
    loop {
        let Some(partials) = first_partials_to_merge(&now) else { break };
        let last = *partials.last().unwrap_or(&0);
        press(&mut now, &mut hand, last);
        for &p in &partials[..partials.len() - 1] {
            if hand.is_none() {
                break;
            }
            press(&mut now, &mut hand, p);
        }
        if hand.is_some() {
            press(&mut now, &mut hand, last);
        }
    }

    // 2. L'ordine voluto: tutte le pile ordinate, poi le caselle vuote.
    let mut target: Vec<Cell> = now.iter().flatten().copied().collect();
    target.sort_by(|a, b| order(a, b).then(b.count.cmp(&a.count)));
    let target: Vec<Option<Cell>> = (0..now.len()).map(|i| target.get(i).copied()).collect();

    // 3. Scambi: per ogni posto, cerca piu' avanti la pila che ci va e portala qui.
    for pos in 0..now.len() {
        if now[pos] == target[pos] {
            continue;
        }
        let Some(want) = target[pos] else { continue };
        let Some(from) = (pos + 1..now.len()).find(|&j| now[j] == Some(want)) else { continue };
        match now[pos] {
            // Il posto e' vuoto: prendi e appoggia.
            None => {
                press(&mut now, &mut hand, from);
                press(&mut now, &mut hand, pos);
            }
            // Oggetti diversi: prendi, scambia, riappoggia.
            Some(here) if here.key != want.key => {
                press(&mut now, &mut hand, from);
                press(&mut now, &mut hand, pos);
                press(&mut now, &mut hand, from);
            }
            // Stesso oggetto, una pila piena e una no: se le scambiassi si unirebbero. Si prende
            // prima quella PIENA, la si versa nell'altra (che diventa piena) e si riappoggia il
            // resto dove stava la piena: i due numeri si sono scambiati.
            Some(here) => {
                let (full, partial) = if want.count > here.count { (from, pos) } else { (pos, from) };
                press(&mut now, &mut hand, full);
                press(&mut now, &mut hand, partial);
                press(&mut now, &mut hand, full);
            }
        }
    }
    clicks
}

/// Le caselle delle pile incomplete del primo oggetto che ne ha piu' di una (in ordine), se c'e'.
fn first_partials_to_merge(slots: &[Option<Cell>]) -> Option<Vec<usize>> {
    for (i, cell) in slots.iter().enumerate() {
        let Some(c) = cell else { continue };
        if c.count >= c.max {
            continue;
        }
        let same: Vec<usize> = (i..slots.len())
            .filter(|&j| slots[j].is_some_and(|o| o.key == c.key && o.count < o.max))
            .collect();
        if same.len() > 1 {
            return Some(same);
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cell(key: usize, count: u32) -> Option<Cell> {
        Some(Cell { key, count, max: 64 })
    }

    /// Rifa i clic del piano e restituisce il risultato (e controlla che la mano resti vuota).
    fn replay(start: &[Option<Cell>], clicks: &[usize]) -> Vec<Option<Cell>> {
        let mut now = start.to_vec();
        let mut hand = None;
        for &i in clicks {
            click(&mut now, &mut hand, i);
        }
        assert_eq!(hand, None, "la mano deve restare vuota");
        now
    }

    fn by_key(a: &Cell, b: &Cell) -> Ordering {
        a.key.cmp(&b.key)
    }

    fn total(slots: &[Option<Cell>], key: usize) -> u32 {
        slots.iter().flatten().filter(|c| c.key == key).map(|c| c.count).sum()
    }

    #[test]
    fn ordina_e_unisce() {
        let start = vec![cell(3, 5), None, cell(1, 64), cell(3, 40), cell(2, 1), None, cell(1, 10), cell(3, 30)];
        let end = replay(&start, &plan(&start, by_key));
        assert_eq!(end, vec![cell(1, 64), cell(1, 10), cell(2, 1), cell(3, 64), cell(3, 11), None, None, None]);
    }

    #[test]
    fn piena_e_incompleta_dello_stesso_oggetto_si_scambiano() {
        // Una pila incompleta PRIMA di una piena: vanno invertite senza unirle.
        let start = vec![cell(1, 20), cell(1, 64)];
        let end = replay(&start, &plan(&start, by_key));
        assert_eq!(end, vec![cell(1, 64), cell(1, 20)]);
    }

    #[test]
    fn gia_in_ordine_nessun_clic() {
        let start = vec![cell(1, 64), cell(2, 3), None];
        assert!(plan(&start, by_key).is_empty());
    }

    #[test]
    fn tanti_casi_a_caso() {
        // Un generatore di numeri "a caso" semplice (sempre gli stessi, cosi' il test e' ripetibile).
        let mut seed: u64 = 12345;
        let mut next = |n: u64| {
            seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
            (seed >> 33) % n
        };
        for _ in 0..500 {
            let len = 1 + next(54) as usize;
            let start: Vec<Option<Cell>> = (0..len)
                .map(|_| match next(4) {
                    0 => None,
                    _ => {
                        let key = next(6) as usize;
                        let max = if key == 5 { 1 } else if key == 4 { 16 } else { 64 };
                        Some(Cell { key, count: 1 + next(max as u64) as u32, max })
                    }
                })
                .collect();
            let end = replay(&start, &plan(&start, by_key));
            // Niente perso, niente inventato.
            for key in 0..6 {
                assert_eq!(total(&start, key), total(&end, key));
            }
            // In ordine, con i vuoti in fondo e al massimo una pila incompleta per oggetto.
            let filled: Vec<Cell> = end.iter().flatten().copied().collect();
            assert!(end[filled.len()..].iter().all(Option::is_none));
            for pair in filled.windows(2) {
                assert!(pair[0].key < pair[1].key || (pair[0].key == pair[1].key && pair[0].count >= pair[1].count));
            }
            for key in 0..6 {
                assert!(filled.iter().filter(|c| c.key == key && c.count < c.max).count() <= 1);
            }
        }
    }
}
