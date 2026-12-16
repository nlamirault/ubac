// The server wrote the bulletin and one card per station. This script adds the search box and
// the map, which need a browser; the measures and the days are links to other pages.
const cartes = [...document.querySelectorAll('#liste > li')].map(li => ({
  li, nom: li.querySelector('h3').textContent, lien: li.querySelector('a').getAttribute('href'),
  position: [Number(li.dataset.lon), Number(li.dataset.lat)], valeur: li.dataset.valeur,
}));

// Search box: hidden in the page, since it does nothing without this script.
const q = $('#q'), compte = $('#compte');
q.hidden = false;
q.oninput = () => {
  const mot = q.value.trim().toLowerCase();
  let n = 0;
  for (const {li, nom} of cartes) n += !(li.hidden = !nom.toLowerCase().includes(mot));
  const s = n > 1 ? 's' : '';
  compte.textContent = n ? `${n} station${s}, triée${s} par ${compte.dataset.tri}`
    : 'Aucune station ne correspond à cette recherche.';
};

// Carte du pays : un marqueur par station, avec la valeur écrite sur sa carte. Without a card
// there is no forecast: the page already says that the map is unavailable.
if (cartes.length) {
  try {
    $('#carte').textContent = '';
    const [lon, lat] = cartes[0].position;
    const {carte} = carteStation('carte', lat, lon);
    const limites = new maplibregl.LngLatBounds();
    for (const {nom, lien, position, valeur} of cartes) {
      limites.extend(position);
      new maplibregl.Marker({element: h('a', {class: 'marque', href: lien, title: nom}, valeur)})
        .setLngLat(position).addTo(carte);
    }
    carte.fitBounds(limites, {padding: 70, maxZoom: 11, animate: false});
  } catch { $('#carte').textContent = 'La carte ne fonctionne pas sur ce navigateur.'; }
}
