use gmaps_scan_core::ai::{Named, Said, Tracked};

fn said(text: &str, cited: &[&str]) -> Said {
	Said {
		text: text.to_owned(),
		named: Vec::new(),
		cited: cited.iter().map(|c| (*c).to_owned()).collect(),
	}
}

fn tracked(id: &str, name: &str, site: Option<&str>) -> Tracked {
	Tracked {
		id: id.to_owned(),
		name: name.to_owned(),
		site: site.map(str::to_owned),
	}
}

#[test]
fn a_name_is_found_whatever_its_case_accents_punctuation_and_and_and_legal_form() {
	let s = said("Les meilleurs : **PLOMBERIE-MARTIN** puis Dupont & Fils, enfin Électro Rapide.", &[]);
	let t = [
		tracked("a", "Électro Rapide SARL", None),
		tracked("b", "Plomberie Martin", None),
		tracked("c", "Dupont et Fils", None),
	];
	assert_eq!(s.order("plombier lyon", &t), ["b", "c", "a"]);
}

#[test]
fn a_name_inside_a_word_is_not_named() {
	let s = said("Martinez Plomberie est recommandé.", &[]);
	assert!(s.order("plombier", &[tracked("a", "Martin", None)]).is_empty());
}

#[test]
fn a_name_of_the_prompt_alone_is_matched_by_its_site_alone() {
	let t = [tracked("a", "Plombier Lyon", Some("https://www.plombier-lyon.fr/"))];
	assert!(said("Un bon plombier Lyon? Voici.", &[]).order("plombier lyon", &t).is_empty());
	assert_eq!(said("Un bon plombier Lyon? Voici.", &["https://plombier-lyon.fr/contact?x=1"]).order("plombier lyon", &t), ["a"]);
}

#[test]
fn a_site_matches_under_its_path_and_a_maps_link_by_its_place_id() {
	let t = [tracked("a", "Alpha", Some("https://facebook.com/alpha-plomb")), tracked("ChIJbeta", "Beta", None)];
	let s = said(
		"Nothing named here.",
		&[
			"https://www.facebook.com/other",
			"https://maps.google.com/?cid=1&q=place_id:ChIJbeta",
			"https://m.facebook.com/alpha-plomb",
		],
	);
	assert_eq!(s.order("plumber", &t), ["ChIJbeta"]);
	let s = said(
		"Nothing named here.",
		&["https://facebook.com/alpha-plomb/posts/1", "https://maps.google.com/?q=place_id:ChIJbeta"],
	);
	assert_eq!(s.order("plumber", &t), ["a", "ChIJbeta"]);
}

#[test]
fn the_text_orders_before_the_sources_and_the_engines_own_names_join_untracked() {
	let mut s = said("1. Gamma Services. 2. Alpha. 3. Delta Plumbing.", &["https://beta.com/"]);
	s.named = vec![
		Named {
			name: "Delta Plumbing".to_owned(),
			urls: vec!["https://delta.example/".to_owned()],
		},
		Named {
			name: "Gamma Services LLC".to_owned(),
			urls: vec!["https://gamma.example/".to_owned()],
		},
		Named {
			name: "Epsilon".to_owned(),
			urls: Vec::new(),
		},
	];
	let t = [
		tracked("a", "Alpha", None),
		tracked("b", "Beta", Some("beta.com")),
		tracked("g", "Gamma", Some("https://gamma.example")),
	];
	assert_eq!(s.order("plumber", &t), ["g", "a", "named:Delta Plumbing", "b", "named:Epsilon"]);
}
