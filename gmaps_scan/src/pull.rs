//! A pull's rounds: what a study lacks at a reach, bought through its host's [`Shopper`], asked again until none is
//! lacking, since whether a page or a quadrant is behind one is known only once it is answered.
use std::{collections::HashSet, time::SystemTime};

use eyre::{Result, eyre};
use gmaps_scan_core::{Ask, Reach, pull::Told};

use crate::{Study, Work};

/// What a pull's asks are paid and held through, and who hears how it goes: the host's money and keys.
pub trait Shopper {
	/// A refusal of the host's own.
	type Stop: From<eyre::Report>;
	/// Before `asks`, a round begun at `began`, are bought.
	fn round(&mut self, asks: &[Ask], round: Round, began: SystemTime) -> Result<(), Self::Stop>;
	/// `ask` bought and held where the next round's work reads it; the USD it came to, 0 when held meanwhile.
	fn buy(&mut self, ask: &Ask) -> Result<f64, Out<Self::Stop>>; // the USD paces the pull's progress alone: what is charged is the host's
	fn told(&mut self, told: Told<'_>);
}

/// Which of a pull's rounds is about to be bought.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Round {
	/// Refused, the pull ends with nothing bought.
	First,
	Next,
}

/// Why a buy did not happen.
#[derive(Debug)]
pub enum Out<S> {
	/// The money ran out: past the first round the pull ends short, holding what it bought.
	Broke(S),
	Stop(S),
}

/// How a pull ended.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Pulled {
	Whole,
	/// The asks of the last round left unbought.
	Short(usize),
}

impl Study {
	/// What this study lacks at `reach` of what `work` holds, bought through `shopper` round after round.
	pub fn pull<S: Shopper>(&self, work: impl Fn() -> Result<Work>, reach: Reach, shopper: &mut S) -> Result<Pulled, S::Stop> {
		let mut bought = HashSet::new();
		let mut round = Round::First;
		//LOOP: a repeated ask errors, so it ends once the study asks for nothing
		loop {
			let began = SystemTime::now();
			let asks = self.asks(&work()?, reach)?;
			if asks.is_empty() {
				return Ok(Pulled::Whole);
			}
			shopper.round(&asks, round, began)?;
			shopper.told(Told::Round(&asks));
			for (i, ask) in asks.iter().enumerate() {
				// what was bought is answered, so asking it again would never end
				if !bought.insert(ask.key().to_string()) {
					return Err(eyre!("placement asked again for {} once it was bought", ask.key()).into());
				}
				match shopper.buy(ask) {
					Ok(usd) => shopper.told(Told::Answered(ask, usd)),
					Err(Out::Broke(_)) if round == Round::Next => return Ok(Pulled::Short(asks.len() - i)),
					Err(Out::Broke(stop) | Out::Stop(stop)) => return Err(stop),
				}
			}
			round = Round::Next;
		}
	}
}
