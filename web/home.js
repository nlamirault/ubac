(async function charger() {
  let dates, stations;
  try { ({dates, stations} = await lire('/api/stations')); }
  catch {
    erreurChargement($('#jour'), charger);
    return;
  }
  // Le chiffre du jour : la neige fraîche si elle tombe quelque part, sinon la neige au sol.
  let s = enTete(stations, 0, 'fraiche_cm');
  const fraiche = s.jours[0].fraiche_cm >= 0.5;
  if (!fraiche) s = enTete(stations, 0, 'neige_cm');
  const j = s.jours[0], lieu = `${s.nom} (${PAYS[s.pays] || s.pays}), vers ${nb(s.alt)} m`;
  $('#cm').replaceChildren(fraiche ? signed('+', j.fraiche_cm) : nb(j.neige_cm), h('small', {}, 'cm'));
  $('#jour').textContent = jourLong(dates[0]) + ' · ' + ciel(j.code);
  $('#cm-nom').textContent = fraiche ? 'Neige fraîche' : 'Neige au sol';
  $('#temp').textContent = `${nb(j.temp_min)} / ${nb(j.temp_max)} °C`;
  $('#detail').replaceChildren(
    // No figure at all for today: the sentence says so instead of naming a station.
    ...(fraiche ? [`Neige fraîche attendue à ${lieu}.`]
      : j.neige_cm == null ? ['Prévision de neige indisponible aujourd’hui.']
      : [`Aucune chute de neige attendue. Le plus de neige au sol : ${lieu}.`]),
    ' ', h('a', {href: '/station/' + s.slug}, 'Voir la fiche ›'));
  // Les trois chiffres du bandeau et le ruban : la neige au sol du jour, de la plus haute à la plus basse.
  const sol = t => t.jours[0].neige_cm;
  $('#s-max').textContent = nb(highest(stations.map(sol))) + ' cm';
  $('#s-nb').textContent = stations.length;
  $('#s-pays').textContent = new Set(stations.map(t => t.pays)).size;
  defiler($('#defile'), [...stations].sort((a, b) => highestFirst(sol(a), sol(b))), t => nb(sol(t)) + ' cm');
  // Chaque carte de pays reçoit ses chiffres du jour ; sans réponse, le texte par défaut reste.
  document.querySelectorAll('[data-pays]').forEach(e => {
    const du = stations.filter(s => s.pays === e.dataset.pays);
    if (!du.length) return;
    const max = highest(du.map(s => s.jours[0].neige_cm));
    e.textContent = `${du.length} station${du.length > 1 ? 's' : ''}` + (max == null ? '' : ` · jusqu’à ${nb(max)} cm au sol`);
  });
})();
