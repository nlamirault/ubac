// Fonctions partagées par les trois pages. PAYS, {code: nom} des pays des stations, est écrit par
// le serveur en tête de ce script (script_pays, dans src/lib.rs) : il n'y a pas de liste ici.
const $ = q => document.querySelector(q);

/** Crée un élément sans passer par innerHTML : les textes venus du réseau restent du texte. */
function h(balise, attributs = {}, ...enfants) {
  const e = document.createElement(balise);
  for (const [cle, valeur] of Object.entries(attributs)) {
    if (cle === 'class') e.className = valeur;
    else if (cle.startsWith('on')) e[cle] = valeur;
    // Set through the DOM: the Content-Security-Policy refuses a style attribute, not this.
    else if (cle === 'style') e.style.cssText = valeur;
    else e.setAttribute(cle, valeur);
  }
  e.append(...enfants);
  return e;
}

async function lire(url, options) {
  const r = await fetch(url, options);
  if (!r.ok) throw new Error(r.status);
  return r.json();
}

/**
 * Error state of a failed forecast load: a message and a retry button take the place of `cible`,
 * the "loading" line of the page. `recommencer` runs the load again, without reloading the page.
 */
function erreurChargement(cible, recommencer) {
  const bouton = h('button', {class: 'bouton clair', type: 'button'}, 'Réessayer');
  // The alert is inserted whole, text included: this is what makes screen readers announce it.
  const bloc = h('div', {class: 'erreur'},
    h('div', {role: 'alert'},
      h('p', {}, 'Prévisions indisponibles'),
      h('p', {}, 'Le chargement a échoué. Réessayez dans un instant.')),
    bouton);
  bouton.onclick = () => {
    bloc.remove();
    cible.hidden = false;
    // The button is gone: focus moves to the loading line instead of falling back to the top of the page.
    cible.tabIndex = -1;
    cible.focus();
    recommencer();
  };
  // A retry that fails again gives the focus back to the new button.
  const apresEssai = document.activeElement === cible;
  cible.hidden = true;
  cible.after(bloc);
  if (apresEssai) bouton.focus();
}

// « || 0 » évite d'afficher « -0 ». A missing value (null) shows an en dash, never a zero.
const nb = n => n == null ? '–' : (Math.round(n) || 0).toLocaleString('fr-FR');
/** Figure with its sign in front; a missing value keeps its dash alone, without the sign. */
const signed = (sign, n) => (n == null ? '' : sign) + nb(n);
/** Rank of a value in a sort or a comparison: a missing value comes after every figure. */
const rank = n => n ?? -Infinity;
/** Order of two values, the highest first; missing values go last. */
const highestFirst = (a, b) => rank(b) - rank(a) || 0;
/** Highest of the values, or null when every one is missing. */
const highest = values => values.reduce((a, b) => rank(b) > rank(a) ? b : a, null);
const versDate = d => new Date(d + 'T12:00');
const jourCourt = d => versDate(d).toLocaleDateString('fr-FR', {weekday: 'short', day: 'numeric'});
const jourLong = d => {
  const j = versDate(d).toLocaleDateString('fr-FR', {weekday: 'long'});
  return j[0].toUpperCase() + j.slice(1);
};
/** Code météo WMO vers un mot. */
const ciel = c => c == null ? '–' : c === 0 ? 'Soleil' : c <= 3 ? 'Nuages' : c <= 48 ? 'Brouillard'
  : (c >= 71 && c <= 77) || c === 85 || c === 86 ? 'Neige' : c >= 95 ? 'Orage' : 'Pluie';

/** Les deux mesures du bulletin : celle qui est choisie pilote le chiffre, la liste et la carte. */
const MESURES = {
  fraiche: {cle: 'fraiche_cm', nom: 'Neige fraîche', signe: '+'},
  sol: {cle: 'neige_cm', nom: 'Neige au sol', signe: ''},
};
/** La station en tête pour une mesure, le jour i. A station without the value never leads one that has it. */
const enTete = (stations, i, cle) => stations.reduce((a, b) => rank(b.jours[i][cle]) > rank(a.jours[i][cle]) ? b : a);

/**
 * Ruban défilant : une station par étiquette, avec sa valeur. La série est écrite deux fois,
 * la seconde cachée aux lecteurs d'écran, pour que l'animation boucle sans saut.
 */
function defiler(cible, stations, valeur) {
  const serie = bis => stations.map(s => h('span', bis ? {class: 'bis', 'aria-hidden': 'true'} : {}, s.nom, h('b', {}, valeur(s))));
  cible.replaceChildren(...serie(false), ...serie(true));
}

const PISTES = {
  novice: ['Vertes', '#1E8E4A'], easy: ['Bleues', '#1D6FE0'], intermediate: ['Rouges', '#D4322A'],
  advanced: ['Noires', '#111111'], autre: ['Autres', '#B45309'], remontee: ['Remontées', '#4A5D78'],
};
const pilule = ([nom, couleur]) => h('li', {}, h('span', {class: 'point', style: `--c:${couleur}`}), nom);

/**
 * MapLibre map of a station: Carto basemap, OpenSnowMap pistes, terrain ready for 3D.
 * The Carto style goes through the server (/map/style.json), which keeps the key to itself.
 */
function carteStation(conteneur, lat, lon) {
  // CSP build of MapLibre: its worker is a file of the site, not a blob: URL.
  maplibregl.setWorkerUrl('/maplibre-gl-csp-worker-4.7.1.js');
  const carte = new maplibregl.Map({
    container: conteneur, center: [lon, lat], zoom: 12.5, maxPitch: 75, cooperativeGestures: true,
    style: location.origin + '/map/style.json',
  });
  carte.addControl(new maplibregl.NavigationControl({visualizePitch: true}));
  const pret = new Promise(ok => carte.on('load', ok)).then(() => {
    carte.addSource('relief', {type: 'raster-dem', encoding: 'terrarium', tileSize: 256, maxzoom: 15,
      tiles: ['https://s3.amazonaws.com/elevation-tiles-prod/terrarium/{z}/{x}/{y}.png'],
      attribution: 'Relief : Terrain Tiles (AWS Open Data)'});
    carte.addSource('pistes', {type: 'raster', tileSize: 256, maxzoom: 18,
      tiles: [location.origin + '/pistes/{z}/{x}/{y}'], attribution: '© OpenSnowMap'});
    carte.addLayer({id: 'pistes', type: 'raster', source: 'pistes'});
  });
  return {carte, pret};
}
