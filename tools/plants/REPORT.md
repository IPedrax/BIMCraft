# The plant library: what the collector made

Fetched 2026-12-24. Made by `tools/plants/collect.py --build`; do not edit by hand.

## Totals

- Entries in the library: 4739
- Of USDA PLANTS, collected 2026-12-19: 1945, of 2186 with characteristics read; 9 of them made anew from the other sources, as USDA's values were another species' (6 with no height, none giving one)
- Of the world's plants, by the other sources of heights: 2794, each with 20 living specimens or more in gardens by GBIF, but for 83 with 5 or more, taken for the regions short of 200 plants
- `library.json.gz`: 1,529,526 bytes (8,879,890 as JSON)

## Entries per habit

| | Entries | Share |
|---|---:|---:|
| perennial | 975 | 20.6 % |
| grass | 723 | 15.3 % |
| shrub | 678 | 14.3 % |
| annual | 502 | 10.6 % |
| tree_round | 455 | 9.6 % |
| shrub_dwarf | 390 | 8.2 % |
| tree_oval | 329 | 6.9 % |
| bulb | 174 | 3.7 % |
| climber | 122 | 2.6 % |
| tree_conical | 83 | 1.8 % |
| fern | 80 | 1.7 % |
| aquatic | 56 | 1.2 % |
| palm | 50 | 1.1 % |
| succulent | 44 | 0.9 % |
| tree_spreading | 43 | 0.9 % |
| groundcover | 31 | 0.7 % |
| tree_columnar | 4 | 0.1 % |

## Entries per region they are native to (TDWG level 1; a plant counts in each of its own)

| | Entries | Share |
|---|---:|---:|
| Temperate Asia | 2016 | 42.5 % |
| Northern America | 1871 | 39.5 % |
| Europe | 1766 | 37.3 % |
| Africa | 1139 | 24.0 % |
| Tropical Asia | 855 | 18.0 % |
| Australasia | 765 | 16.1 % |
| Southern America | 555 | 11.7 % |
| Pacific | 200 | 4.2 % |
| (not known) | 63 | 1.3 % |

## Crowns by default

No source says the crown of 440 trees, so theirs is BIMCraft's own default (385 `tree_round`, 52 `tree_conical`, 2 `tree_spreading`, 1 `tree_columnar`), and their `sources` say `default`: conical for a conifer, round for another, and by the collector's short table for Cedrus libani, Cupressus sempervirens, Pinus pinea.

## Coverage per field

| Field | Entries with a value | Share | Of USDA's plants | Of the others |
|---|---:|---:|---:|---:|
| `mature_height` | 4733 | 99.9 % | 1936 | 2797 |
| `mature_spread` | 218 | 4.6 % | 117 | 101 |
| `leaf` | 2659 | 56.1 % | 1936 | 723 |
| `growth_rate` | 1862 | 39.3 % | 1862 | 0 |
| `water_need` | 1790 | 37.8 % | 1790 | 0 |
| `water_mm_week` | 0 | 0.0 % | 0 | 0 |
| `min_temp_c` | 1930 | 40.7 % | 1930 | 0 |
| `light` | 1889 | 39.9 % | 1889 | 0 |
| `soil` | 1898 | 40.1 % | 1898 | 0 |
| `ph` | 1902 | 40.1 % | 1902 | 0 |
| `foliage_color` | 1922 | 40.6 % | 1922 | 0 |
| `flower_color` | 881 | 18.6 % | 881 | 0 |
| `bloom` | 3333 | 70.3 % | 1811 | 1522 |
| `uses` | 886 | 18.7 % | 269 | 617 |
| `native` | 4676 | 98.7 % | 1878 | 2798 |
| `years_to_mature` | 27 | 0.6 % | 12 | 15 |

## Where each measure is from

| Source | `mature_height` | `mature_spread` | `years_to_mature` |
|---|---:|---:|---:|
| `usda` | 1936 | 0 | 0 |
| `austraits` | 1085 | 0 | 0 |
| `ukrtrait` | 1504 | 0 | 0 |
| `brot` | 54 | 0 | 0 |
| `dantas` | 61 | 0 | 0 |
| `palmtraits` | 33 | 0 | 0 |
| `tallo` | 53 | 97 | 0 |
| `berlin` | 7 | 74 | 23 |
| `utd` | 0 | 47 | 4 |

## How measured trees stand to a mature height

Each species' percentile of all its trees measured, of every age, over the mature height USDA gives it: the middle species of those with 50 trees or more. The span taken as mature is the 90th to the 98th.

| Trees of | Species | 50th | 75th | 90th | 95th | 98th | 99th |
|---|---:|---:|---:|---:|---:|---:|---:|
| `tallo` | 155 | 0.52 | 0.71 | 0.90 | 0.98 | 1.10 | 1.17 |
| `berlin` | 69 | 0.54 | 0.66 | 0.81 | 0.85 | 0.93 | 1.03 |
| `utd` | 56 | 0.56 | 0.73 | 0.89 | 0.96 | 1.03 | 1.08 |

## Common names per language

The languages the app is translated to first, then the twenty with most names.

| Language | Entries with a name | Share |
|---|---:|---:|
| en | 3769 | 79.5 % |
| cs | 2059 | 43.4 % |
| de | 2181 | 46.0 % |
| es | 672 | 14.2 % |
| fr | 1636 | 34.5 % |
| it | 424 | 8.9 % |
| nl | 1632 | 34.4 % |
| pl | 1873 | 39.5 % |
| pt | 590 | 12.4 % |
| tr | 702 | 14.8 % |
| vi | 506 | 10.7 % |
| zh | 2807 | 59.2 % |
| zh-tw | 1635 | 34.5 % |
| fi | 2069 | 43.7 % |
| ru | 1990 | 42.0 % |
| ar | 1971 | 41.6 % |
| zh-cn | 1963 | 41.4 % |
| arz | 1954 | 41.2 % |
| sv | 1942 | 41.0 % |
| zh-hans | 1883 | 39.7 % |
| nb | 1798 | 37.9 % |
| fa | 1695 | 35.8 % |
| nn | 1577 | 33.3 % |
| ja | 1464 | 30.9 % |
| bg | 1460 | 30.8 % |
| et | 1443 | 30.4 % |
| cy | 1389 | 29.3 % |
| sl | 1323 | 27.9 % |
| hsb | 1226 | 25.9 % |
| hu | 1223 | 25.8 % |
| uk | 1206 | 25.4 % |
| be | 1194 | 25.2 % |
| da | 1092 | 23.0 % |

477 languages in all.

## Conflicts between sources

### Families, of USDA's plants

221 logged, 200 of them listed; a family is GBIF's, then WCVP's, then USDA's.

- Acer circinatum: `family` kept Sapindaceae; usda: Aceraceae
- Acer floridanum: `family` kept Sapindaceae; usda: Aceraceae
- Acer tataricum: `family` kept Sapindaceae; usda: Aceraceae
- Acer glabrum: `family` kept Sapindaceae; usda: Aceraceae
- Acer glabrum douglasii: `family` kept Sapindaceae; usda: Aceraceae
- Acer grandidentatum: `family` kept Sapindaceae; usda: Aceraceae
- Acer macrophyllum: `family` kept Sapindaceae; usda: Aceraceae
- Acer negundo: `family` kept Sapindaceae; usda: Aceraceae
- Acer nigrum: `family` kept Sapindaceae; usda: Aceraceae
- Acer pensylvanicum: `family` kept Sapindaceae; usda: Aceraceae
- Acer platanoides: `family` kept Sapindaceae; usda: Aceraceae
- Acer pseudoplatanus: `family` kept Sapindaceae; usda: Aceraceae
- Acer rubrum: `family` kept Sapindaceae; usda: Aceraceae
- Acer saccharinum: `family` kept Sapindaceae; usda: Aceraceae
- Acer saccharum: `family` kept Sapindaceae; usda: Aceraceae
- Acer spicatum: `family` kept Sapindaceae; usda: Aceraceae
- Aesculus californica: `family` kept Sapindaceae; usda: Hippocastanaceae
- Aesculus flava: `family` kept Sapindaceae; usda: Hippocastanaceae
- Aesculus glabra: `family` kept Sapindaceae; usda: Hippocastanaceae
- Aesculus pavia: `family` kept Sapindaceae; usda: Hippocastanaceae
- Aesculus sylvatica: `family` kept Sapindaceae; usda: Hippocastanaceae
- Agave americana: `family` kept Asparagaceae; usda: Agavaceae
- Agave utahensis: `family` kept Asparagaceae; usda: Agavaceae
- Allium acuminatum: `family` kept Amaryllidaceae; usda: Liliaceae
- Allium douglasii: `family` kept Amaryllidaceae; usda: Liliaceae
- Allium textile: `family` kept Amaryllidaceae; usda: Liliaceae
- Allium tolmiei: `family` kept Amaryllidaceae; usda: Liliaceae
- Allium validum: `family` kept Amaryllidaceae; usda: Liliaceae
- Asclepias incarnata: `family` kept Apocynaceae; usda: Asclepiadaceae
- Asclepias speciosa: `family` kept Apocynaceae; usda: Asclepiadaceae
- Asclepias tuberosa: `family` kept Apocynaceae; usda: Asclepiadaceae
- Atriplex canescens: `family` kept Amaranthaceae; usda: Chenopodiaceae
- Atriplex confertifolia: `family` kept Amaranthaceae; usda: Chenopodiaceae
- Atriplex gardneri: `family` kept Amaranthaceae; usda: Chenopodiaceae
- Athyrium filix-femina: `family` kept Athyriaceae; wcvp: Aspleniaceae
- Athyrium filix-femina: `family` kept Athyriaceae; usda: Dryopteridaceae
- Atriplex lentiformis: `family` kept Amaranthaceae; usda: Chenopodiaceae
- Atriplex nummularia: `family` kept Amaranthaceae; usda: Chenopodiaceae
- Atriplex polycarpa: `family` kept Amaranthaceae; usda: Chenopodiaceae
- Avicennia germinans: `family` kept Acanthaceae; usda: Verbenaceae
- Neokochia americana: `family` kept Amaranthaceae; usda: Chenopodiaceae
- Bassia hyssopifolia: `family` kept Amaranthaceae; usda: Chenopodiaceae
- Bacopa rotundifolia: `family` kept Plantaginaceae; usda: Scrophulariaceae
- Bassia scoparia: `family` kept Amaranthaceae; usda: Chenopodiaceae
- Blechnum spicant: `family` kept Aspleniaceae; usda: Blechnaceae
- Callicarpa americana: `family` kept Lamiaceae; usda: Verbenaceae
- Calophyllum antillanum: `family` kept Calophyllaceae; usda: Clusiaceae
- Castilleja angustifolia: `family` kept Orobanchaceae; usda: Scrophulariaceae
- Castilleja applegatei: `family` kept Orobanchaceae; usda: Scrophulariaceae
- Casearia arborea: `family` kept Salicaceae; usda: Flacourtiaceae
- Castilleja coccinea: `family` kept Orobanchaceae; usda: Scrophulariaceae
- Castilleja hispida: `family` kept Orobanchaceae; usda: Scrophulariaceae
- Calophyllum inophyllum: `family` kept Calophyllaceae; usda: Clusiaceae
- Callitriche palustris: `family` kept Plantaginaceae; usda: Callitrichaceae
- Camassia quamash: `family` kept Asparagaceae; usda: Liliaceae
- Camassia scilloides: `family` kept Asparagaceae; usda: Liliaceae
- Castilleja sessiliflora: `family` kept Orobanchaceae; usda: Scrophulariaceae
- Celtis iguanaea: `family` kept Cannabaceae; usda: Ulmaceae
- Celtis laevigata: `family` kept Cannabaceae; usda: Ulmaceae
- Celtis reticulata: `family` kept Cannabaceae; usda: Ulmaceae
- Celtis occidentalis: `family` kept Cannabaceae; usda: Ulmaceae
- Ceiba pentandra: `family` kept Malvaceae; usda: Bombacaceae
- Cecropia schreberiana: `family` kept Urticaceae; usda: Cecropiaceae
- Chenopodium rubrum: `family` kept Amaranthaceae; usda: Chenopodiaceae
- Chimaphila umbellata: `family` kept Ericaceae; usda: Pyrolaceae
- Cibotium chamissoi: `family` kept Cibotiaceae; wcvp: Cyatheaceae
- Cibotium chamissoi: `family` kept Cibotiaceae; usda: Dicksoniaceae
- Cleome lutea: `family` kept Cleomaceae; usda: Capparaceae
- Claytonia perfoliata: `family` kept Montiaceae; usda: Portulacaceae
- Cleomella platycarpa: `family` kept Cleomaceae; usda: Capparaceae
- Cleome serrulata: `family` kept Cleomaceae; usda: Capparaceae
- Cordia alliodora: `family` kept Cordiaceae; wcvp: Boraginaceae
- Cordia alliodora: `family` kept Cordiaceae; usda: Boraginaceae
- Corydalis caseana: `family` kept Papaveraceae; usda: Fumariaceae
- Corydalis flavula: `family` kept Papaveraceae; usda: Fumariaceae
- Cordyline fruticosa: `family` kept Asparagaceae; usda: Liliaceae
- Cordia laevigata: `family` kept Cordiaceae; wcvp: Boraginaceae
- Cordia laevigata: `family` kept Cordiaceae; usda: Boraginaceae
- Chloropyron maritimum: `family` kept Orobanchaceae; usda: Scrophulariaceae
- Convallaria majalis: `family` kept Asparagaceae; usda: Liliaceae
- Collinsia parviflora: `family` kept Plantaginaceae; usda: Scrophulariaceae
- Cordylanthus ramosus: `family` kept Orobanchaceae; usda: Scrophulariaceae
- Cordia subcordata: `family` kept Cordiaceae; wcvp: Boraginaceae
- Cordia subcordata: `family` kept Cordiaceae; usda: Boraginaceae
- Dasylirion wheeleri: `family` kept Asparagaceae; usda: Liliaceae
- Dicentra formosa: `family` kept Papaveraceae; usda: Fumariaceae
- Digitalis purpurea: `family` kept Plantaginaceae; usda: Scrophulariaceae
- Dryopteris cristata: `family` kept Dryopteridaceae; wcvp: Polypodiaceae
- Dracaena fragrans: `family` kept Asparagaceae; usda: Agavaceae
- Empetrum nigrum: `family` kept Ericaceae; usda: Empetraceae
- Eriodictyon californicum: `family` kept Namaceae; wcvp: Boraginaceae
- Eriodictyon californicum: `family` kept Namaceae; usda: Hydrophyllaceae
- Fremontodendron californicum: `family` kept Malvaceae; usda: Sterculiaceae
- Furcraea tuberosa: `family` kept Asparagaceae; usda: Agavaceae
- Grayia spinosa: `family` kept Amaranthaceae; usda: Chenopodiaceae
- Heliotropium curassavicum: `family` kept Heliotropiaceae; wcvp: Boraginaceae
- Heliotropium curassavicum: `family` kept Heliotropiaceae; usda: Boraginaceae
- Hesperoyucca whipplei: `family` kept Asparagaceae; usda: Agavaceae
- Hippuris vulgaris: `family` kept Plantaginaceae; usda: Hippuridaceae
- Hypericum anagalloides: `family` kept Hypericaceae; usda: Clusiaceae
- Hypericum ascyron: `family` kept Hypericaceae; usda: Clusiaceae
- Hypericum boreale: `family` kept Hypericaceae; usda: Clusiaceae
- Hypericum calycinum: `family` kept Hypericaceae; usda: Clusiaceae
- Hydrophyllum capitatum: `family` kept Hydrophyllaceae; wcvp: Boraginaceae
- Hypericum cistifolium: `family` kept Hypericaceae; usda: Clusiaceae
- Hypericum crux-andreae: `family` kept Hypericaceae; usda: Clusiaceae
- Hypericum densiflorum: `family` kept Hypericaceae; usda: Clusiaceae
- Hypericum denticulatum: `family` kept Hypericaceae; usda: Clusiaceae
- Hypericum fasciculatum: `family` kept Hypericaceae; usda: Clusiaceae
- Hypericum galioides: `family` kept Hypericaceae; usda: Clusiaceae
- Hypericum gentianoides: `family` kept Hypericaceae; usda: Clusiaceae
- Hypoxis hirsuta: `family` kept Hypoxidaceae; usda: Liliaceae
- Hymenocallis liriosme: `family` kept Amaryllidaceae; usda: Liliaceae
- Hypericum mutilum: `family` kept Hypericaceae; usda: Clusiaceae
- Hydrophyllum occidentale: `family` kept Hydrophyllaceae; wcvp: Boraginaceae
- Hymenocallis occidentalis occidentalis: `family` kept Amaryllidaceae; usda: Liliaceae
- Hypericum prolificum: `family` kept Hypericaceae; usda: Clusiaceae
- Hypericum punctatum: `family` kept Hypericaceae; usda: Clusiaceae
- Hydrolea quadrivalvis: `family` kept Hydroleaceae; usda: Hydrophyllaceae
- Itea virginica: `family` kept Iteaceae; usda: Grossulariaceae
- Krascheninnikovia lanata: `family` kept Amaranthaceae; usda: Chenopodiaceae
- Lemna trisulca: `family` kept Araceae; usda: Lemnaceae
- Lemna valdiviana: `family` kept Araceae; usda: Lemnaceae
- Liriope muscari: `family` kept Asparagaceae; usda: Liliaceae
- Liquidambar styraciflua: `family` kept Altingiaceae; usda: Hamamelidaceae
- Mammea americana: `family` kept Calophyllaceae; usda: Clusiaceae
- Maurandella antirrhiniflora: `family` kept Plantaginaceae; usda: Scrophulariaceae
- Mimulus alatus: `family` kept Phrymaceae; usda: Scrophulariaceae
- Erythranthe cardinalis: `family` kept Phrymaceae; usda: Scrophulariaceae
- Mimulus dentatus: `family` kept Phrymaceae; usda: Scrophulariaceae
- Mimulus guttatus: `family` kept Phrymaceae; usda: Scrophulariaceae
- Mimulus nanus: `family` kept Phrymaceae; usda: Scrophulariaceae
- Erythranthe primuloides: `family` kept Phrymaceae; usda: Scrophulariaceae
- Erythranthe suksdorfii: `family` kept Phrymaceae; usda: Scrophulariaceae
- Blitum nuttallianum: `family` kept Amaranthaceae; usda: Chenopodiaceae
- Myoporum sandwicense: `family` kept Scrophulariaceae; usda: Myoporaceae
- Najas flexilis: `family` kept Hydrocharitaceae; usda: Najadaceae
- Najas guadalupensis: `family` kept Hydrocharitaceae; usda: Najadaceae
- Najas minor: `family` kept Hydrocharitaceae; usda: Najadaceae
- Nemophila maculata: `family` kept Hydrophyllaceae; wcvp: Boraginaceae
- Nitrophila occidentalis: `family` kept Amaranthaceae; usda: Chenopodiaceae
- Nolina microcarpa: `family` kept Asparagaceae; usda: Liliaceae
- Nyssa aquatica: `family` kept Nyssaceae; usda: Cornaceae
- Nyssa biflora: `family` kept Nyssaceae; usda: Cornaceae
- Nyssa ogeche: `family` kept Nyssaceae; usda: Cornaceae
- Nyssa sylvatica: `family` kept Nyssaceae; usda: Cornaceae
- Orthocarpus luteus: `family` kept Orobanchaceae; usda: Scrophulariaceae
- Orthocarpus tenuifolius: `family` kept Orobanchaceae; usda: Scrophulariaceae
- Parnassia fimbriata: `family` kept Parnassiaceae; wcvp: Celastraceae
- Parnassia fimbriata: `family` kept Parnassiaceae; usda: Saxifragaceae
- Parnassia palustris: `family` kept Parnassiaceae; wcvp: Celastraceae
- Parnassia palustris: `family` kept Parnassiaceae; usda: Saxifragaceae
- Paulownia tomentosa: `family` kept Paulowniaceae; usda: Scrophulariaceae
- Penstemon acuminatus: `family` kept Plantaginaceae; usda: Scrophulariaceae
- Penstemon albertinus: `family` kept Plantaginaceae; usda: Scrophulariaceae
- Penstemon angustifolius: `family` kept Plantaginaceae; usda: Scrophulariaceae
- Pedicularis canadensis: `family` kept Orobanchaceae; usda: Scrophulariaceae
- Penstemon confertus: `family` kept Plantaginaceae; usda: Scrophulariaceae
- Penstemon cyananthus: `family` kept Plantaginaceae; usda: Scrophulariaceae
- Penstemon deustus: `family` kept Plantaginaceae; usda: Scrophulariaceae
- Penstemon digitalis: `family` kept Plantaginaceae; usda: Scrophulariaceae
- Petitia domingensis: `family` kept Lamiaceae; usda: Verbenaceae
- Penstemon eatonii: `family` kept Plantaginaceae; usda: Scrophulariaceae
- Penstemon fruticosus: `family` kept Plantaginaceae; usda: Scrophulariaceae
- Penstemon gairdneri: `family` kept Plantaginaceae; usda: Scrophulariaceae
- Penstemon glaber: `family` kept Plantaginaceae; usda: Scrophulariaceae
- Pedicularis groenlandica: `family` kept Orobanchaceae; usda: Scrophulariaceae
- Penstemon laetus: `family` kept Plantaginaceae; usda: Scrophulariaceae
- Penstemon lyalli: `family` kept Plantaginaceae; usda: Scrophulariaceae
- Penstemon newberryi: `family` kept Plantaginaceae; usda: Scrophulariaceae
- Penstemon rydbergii: `family` kept Plantaginaceae; usda: Scrophulariaceae
- Penthorum sedoides: `family` kept Penthoraceae; usda: Crassulaceae
- Penstemon speciosus: `family` kept Plantaginaceae; usda: Scrophulariaceae
- Penstemon strictus: `family` kept Plantaginaceae; usda: Scrophulariaceae
- Penstemon venustus: `family` kept Plantaginaceae; usda: Scrophulariaceae
- Penstemon whippleanus: `family` kept Plantaginaceae; usda: Scrophulariaceae
- Penstemon wilcoxii: `family` kept Plantaginaceae; usda: Scrophulariaceae
- Phacelia hastata: `family` kept Hydrophyllaceae; wcvp: Boraginaceae
- Phacelia tanacetifolia: `family` kept Hydrophyllaceae; wcvp: Boraginaceae
- Polystichum munitum: `family` kept Dryopteridaceae; wcvp: Polypodiaceae
- Punica granatum: `family` kept Lythraceae; usda: Punicaceae
- Salicornia virginica: `family` kept Amaranthaceae; usda: Chenopodiaceae
- Sambucus canadensis: `family` kept Viburnaceae; usda: Caprifoliaceae
- Sambucus cerulea: `family` kept Viburnaceae; usda: Caprifoliaceae
- Sambucus racemosa racemosa: `family` kept Viburnaceae; usda: Caprifoliaceae
- Salicornia rubra: `family` kept Amaranthaceae; usda: Chenopodiaceae
- Sarcobatus vermiculatus: `family` kept Sarcobataceae; usda: Chenopodiaceae
- Lomelosia caucasica: `family` kept Caprifoliaceae; usda: Dipsacaceae
- Sparganium americanum: `family` kept Typhaceae; usda: Sparganiaceae
- Sparganium eurycarpum: `family` kept Typhaceae; usda: Sparganiaceae
- Amauropelta noveboracensis: `family` kept Thelypteridaceae; wcvp: Aspleniaceae
- Tilia americana: `family` kept Malvaceae; usda: Tiliaceae
- Tilia americana heterophylla: `family` kept Malvaceae; usda: Tiliaceae
- Tilia cordata: `family` kept Malvaceae; usda: Tiliaceae
- Triteleia grandiflora: `family` kept Asparagaceae; usda: Liliaceae
- Valeriana occidentalis: `family` kept Caprifoliaceae; usda: Valerianaceae
- Veronica americana: `family` kept Plantaginaceae; usda: Scrophulariaceae
- Veratrum californicum: `family` kept Melanthiaceae; usda: Liliaceae
- Veronica wormskjoldii: `family` kept Plantaginaceae; usda: Scrophulariaceae
- Viburnum acerifolium: `family` kept Viburnaceae; usda: Caprifoliaceae

### Heights

594 plants' heights where another source's middle is more than 1.5 times the one kept, or less than 1/1.5 of it. The first source in the order usda, austraits, ukrtrait, brot, dantas, palmtraits, tallo, berlin is kept; of a plant not native to Australasia, `austraits` after the other floras.

- Abies amabilis: kept 50.292 m (usda); tallo: 25.5 to 33.2 m
- Abies concolor: kept 36.576 m (usda); berlin: 20 to 24 m
- Abies magnifica: kept 45.72 m (usda); tallo: 13 to 32 m
- Acacia melanoxylon: kept 12.192 m (usda); tallo: 32 to 39.1 m
- Acer negundo: kept 18.288 m (usda); austraits: 8 to 15 m
- Acer platanoides: kept 15.24 m (usda); ukrtrait: 27.5 to 27.5 m
- Acer platanoides: kept 15.24 m (usda); tallo: 31.2 to 35.8 m
- Acer platanoides: kept 15.24 m (usda); berlin: 22 to 25 m
- Acer pseudoplatanus: kept 21.336 m (usda); tallo: 31.4 to 35 m
- Acer rubrum: kept 20.726 m (usda); ukrtrait: 32.5 to 32.5 m
- Acer rubrum: kept 20.726 m (usda); berlin: 12 to 15 m
- Acer saccharinum: kept 27.432 m (usda); austraits: 8 to 20 m
- Acer tataricum: kept 6.096 m (usda); berlin: 12 to 14 m
- Achillea millefolium: kept 0.914 m (usda); austraits: 0.1 to 0.8 m
- Achillea millefolium: kept 0.914 m (usda); ukrtrait: 0.425 to 0.425 m
- Adiantum capillus-veneris: kept 0.518 m (usda); austraits: 0.1 to 0.2 m
- Adiantum capillus-veneris: kept 0.518 m (usda); ukrtrait: 0.25 to 0.25 m
- Aesculus glabra: kept 20.726 m (usda); ukrtrait: 12.5 to 12.5 m
- Agave americana: kept 1.829 m (usda); austraits: 2 to 4 m
- Agrostis capillaris: kept 0.61 m (usda); austraits: 0.2 to 0.5 m
- Agrostis gigantea: kept 0.61 m (usda); austraits: 1 to 1 m
- Agrostis stolonifera: kept 0.61 m (usda); austraits: 0.08 to 0.4 m
- Ailanthus altissima: kept 16.764 m (usda); austraits: 8 to 10 m
- Ajuga reptans: kept 0.091 m (usda); austraits: 0.3 to 0.3 m
- Ajuga reptans: kept 0.091 m (usda); ukrtrait: 0.225 to 0.225 m
- Alisma plantago-aquatica: kept 0.914 m (usda); austraits: 1.5 to 1.5 m
- Alisma plantago-aquatica: kept 0.914 m (usda); ukrtrait: 0.55 to 0.55 m
- Alnus alnobetula: kept 3.048 m (usda); ukrtrait: 1.25 to 1.25 m
- Alnus alnobetula: kept 3.048 m (usda); tallo: 4.7 to 6.8 m
- Alnus glutinosa: kept 13.716 m (usda); tallo: 30 to 33.2 m
- Alnus glutinosa: kept 13.716 m (usda); berlin: 26 to 29 m
- Alnus incana: kept 7.62 m (usda); tallo: 15.5 to 17.8 m
- Alnus incana: kept 7.62 m (usda); berlin: 23 to 28 m
- Alopecurus aequalis: kept 0.762 m (usda); ukrtrait: 0.325 to 0.325 m
- Alopecurus geniculatus: kept 0.61 m (usda); austraits: 0.15 to 0.5 m
- Alopecurus geniculatus: kept 0.61 m (usda); ukrtrait: 0.4 to 0.4 m
- Alopecurus myosuroides: kept 0.701 m (usda); austraits: 0.175 to 0.7 m
- Alopecurus myosuroides: kept 0.701 m (usda); ukrtrait: 0.35 to 0.35 m
- Alopecurus pratensis: kept 0.914 m (usda); austraits: 0.3 to 0.9 m
- Alternanthera philoxeroides: kept 0.061 m (usda); austraits: 0.5 to 0.5 m
- Amelanchier canadensis: kept 7.01 m (usda); ukrtrait: 4 to 4 m
- Amelanchier laevis: kept 10.668 m (usda); tallo: 17.3 to 18.7 m
- Amorpha fruticosa: kept 4.572 m (usda); ukrtrait: 2 to 2 m
- Amsinckia lycopsoides: kept 0.914 m (usda); austraits: 0.2 to 0.5 m
- Amyris elemifera: kept 4.877 m (usda); tallo: 5.9 to 11.3 m
- Annona glabra: kept 3.048 m (usda); austraits: 6 to 8 m
- Araucaria heterophylla: kept 15.24 m (usda); austraits: 70 to 70 m
- Argentina anserina: kept 0.152 m (usda); austraits: 0.3 to 0.3 m
- Argentina anserina: kept 0.152 m (usda); ukrtrait: 0.275 to 0.275 m
- Astragalus cicer: kept 0.914 m (usda); ukrtrait: 0.5 to 0.5 m
- Atriplex canescens: kept 1.219 m (usda); austraits: 0.8 to 0.8 m
- Atriplex lentiformis: kept 3.048 m (usda); austraits: 1.5 to 1.5 m
- Avena fatua: kept 1.219 m (usda); ukrtrait: 0.6 to 0.6 m
- Avena strigosa: kept 0.61 m (usda); austraits: 1.2 to 1.2 m
- Avenella flexuosa: kept 0.792 m (usda); ukrtrait: 0.5 to 0.5 m
- Avicennia germinans: kept 9.144 m (usda); tallo: 20.2 to 25.3 m
- Axonopus compressus: kept 0.305 m (usda); austraits: 0.6 to 0.6 m
- Bassia hyssopifolia: kept 0.244 m (usda); austraits: 1 to 1 m
- Bassia hyssopifolia: kept 0.244 m (usda); ukrtrait: 0.6 to 0.6 m
- Bassia scoparia: kept 1.494 m (usda); ukrtrait: 0.4 to 0.4 m
- Berula erecta: kept 0.853 m (usda); ukrtrait: 0.55 to 0.55 m
- Betula pendula: kept 18.288 m (usda); tallo: 29.1 to 35 m
- Bidens cernua: kept 0.975 m (usda); ukrtrait: 0.3 to 0.3 m
- Bidens frondosa: kept 1.219 m (usda); ukrtrait: 0.6 to 0.6 m
- Bidens tripartita: kept 1.067 m (usda); austraits: 0.2 to 1 m
- Bidens tripartita: kept 1.067 m (usda); ukrtrait: 0.375 to 0.375 m
- Blechnum spicant: kept 1.067 m (usda); ukrtrait: 0.35 to 0.35 m
- Bothriochloa pertusa: kept 0.914 m (usda); austraits: 0.1 to 0.65 m
- Botrychium lunaria: kept 0.305 m (usda); austraits: 0.07 to 0.15 m
- Botrychium lunaria: kept 0.305 m (usda); ukrtrait: 0.175 to 0.175 m
- Botrychium virginianum: kept 0.427 m (usda); ukrtrait: 0.275 to 0.275 m
- Brassica napus: kept 1.219 m (usda); ukrtrait: 0.75 to 0.75 m
- Briza maxima: kept 0.61 m (usda); austraits: 0.2 to 0.6 m
- Bromus inermis: kept 0.762 m (usda); ukrtrait: 1.15 to 1.15 m
- Bromus rubens: kept 0.396 m (usda); austraits: 0.125 to 0.4 m
- Caesalpinia gilliesii: kept 10.668 m (usda); austraits: 1.75 to 3 m
- Caesalpinia gilliesii: kept 10.668 m (usda); ukrtrait: 3.5 to 3.5 m
- Cajanus cajan: kept 3.048 m (usda); austraits: 0.5 to 3 m
- Callitriche palustris: kept 0.244 m (usda); ukrtrait: 1 to 1 m
- Calophyllum inophyllum: kept 12.192 m (usda); austraits: 20 to 22.5 m
- Caltha palustris: kept 0.61 m (usda); ukrtrait: 0.325 to 0.325 m
- Campsis radicans: kept 0.61 m (usda); austraits: 3 to 3 m
- Campsis radicans: kept 0.61 m (usda); ukrtrait: 10 to 10 m
- Carex atherodes: kept 1.524 m (usda); ukrtrait: 0.7 to 0.7 m
- Carex bigelowii: kept 0.122 m (usda); ukrtrait: 0.2 to 0.2 m
- Carex capillaris: kept 0.518 m (usda); ukrtrait: 0.19 to 0.19 m
- Carex diandra: kept 0.914 m (usda); ukrtrait: 0.6 to 0.6 m
- Carex echinata: kept 0.457 m (usda); ukrtrait: 0.275 to 0.275 m
- Carex limosa: kept 0.549 m (usda); ukrtrait: 0.35 to 0.35 m
- Carex rostrata: kept 1.067 m (usda); ukrtrait: 0.65 to 0.65 m
- Carya illinoinensis: kept 36.576 m (usda); ukrtrait: 17.5 to 17.5 m
- Carya ovata: kept 22.86 m (usda); ukrtrait: 15 to 15 m
- Casuarina cunninghamiana: kept 30.48 m (usda); austraits: 15 to 25 m
- Casuarina equisetifolia: kept 30.48 m (usda); austraits: 6 to 20 m
- Cedrus deodara: kept 18.288 m (usda); austraits: 40 to 40 m
- Cedrus deodara: kept 18.288 m (usda); tallo: 30.1 to 41.9 m
- Celtis iguanaea: kept 3.048 m (usda); dantas: 7 to 7 m
- Celtis occidentalis: kept 18.288 m (usda); ukrtrait: 1.5 to 1.5 m
- Cenchrus ciliaris: kept 0.914 m (usda); austraits: 0.2 to 0.75 m
- Chamaecyparis lawsoniana: kept 60.96 m (usda); ukrtrait: 16 to 16 m
- Chamaecyparis lawsoniana: kept 60.96 m (usda); berlin: 17 to 20 m
- Chamaedaphne calyculata: kept 1.219 m (usda); ukrtrait: 0.325 to 0.325 m
- Chenopodium rubrum: kept 0.914 m (usda); ukrtrait: 0.55 to 0.55 m
- Chimaphila umbellata: kept 0.457 m (usda); ukrtrait: 0.15 to 0.15 m
- Chrysophyllum argenteum: kept 4.572 m (usda); tallo: 21.2 to 27.7 m
- Cichorium intybus: kept 0.61 m (usda); austraits: 1 to 1.35 m
- Circaea alpina: kept 0.274 m (usda); ukrtrait: 0.15 to 0.15 m
- Cocos nucifera: kept 18.288 m (usda); austraits: 30 to 32.5 m
- Cocos nucifera: kept 18.288 m (usda); palmtraits: 35 to 35 m
- Cornus drummondii: kept 6.096 m (usda); tallo: 3 to 4.1 m
- Cornus mas: kept 7.925 m (usda); ukrtrait: 4.5 to 4.5 m
- Cotoneaster horizontalis: kept 1.219 m (usda); austraits: 0.5 to 0.5 m
- Crataegus crus-galli: kept 9.144 m (usda); ukrtrait: 4 to 4 m
- Crataegus monogyna: kept 6.096 m (usda); austraits: 10 to 10 m
- Crataegus monogyna: kept 6.096 m (usda); berlin: 10 to 12 m
- Cryptomeria japonica: kept 16.764 m (usda); tallo: 25.2 to 32.8 m
- Cynodon dactylon: kept 0.427 m (usda); austraits: 0.05 to 0.3 m
- Cyperus compressus: kept 0.305 m (usda); austraits: 0.1 to 0.25 m
- Cyperus esculentus: kept 0.213 m (usda); ukrtrait: 0.4 to 0.4 m
- Cyperus flavescens: kept 0.61 m (usda); ukrtrait: 0.225 to 0.225 m
- Cyperus haspan: kept 0.975 m (usda); austraits: 0.2 to 0.6 m
- Cytisus scoparius: kept 2.134 m (usda); ukrtrait: 1.25 to 1.25 m
- Dactylis glomerata: kept 0.914 m (usda); austraits: 1.4 to 1.4 m
- Desmanthus virgatus: kept 0.61 m (usda); austraits: 2 to 2 m
- Digitalis purpurea: kept 1.524 m (usda); ukrtrait: 0.8 to 0.8 m
- Digitaria eriantha: kept 0.61 m (usda); austraits: 1 to 1 m
- Dodonaea viscosa: kept 4.572 m (usda); austraits: 0.75 to 4.5 m
- Echinacea purpurea: kept 0.366 m (usda); ukrtrait: 1 to 1 m
- Echinochloa colonum: kept 0.61 m (usda); austraits: 0.2 to 0.6 m
- Eclipta prostrata: kept 0.975 m (usda); austraits: 0.3 to 0.7 m
- Ehrharta calycina: kept 1.219 m (usda); austraits: 0.3 to 0.7 m
- Elaeagnus angustifolia: kept 10.668 m (usda); ukrtrait: 7 to 7 m
- Eleocharis acicularis: kept 0.213 m (usda); ukrtrait: 0.075 to 0.075 m
- Eleocharis ovata: kept 0.457 m (usda); ukrtrait: 0.125 to 0.125 m
- Eleocharis palustris: kept 0.396 m (usda); ukrtrait: 0.625 to 0.625 m
- Eleocharis parvula: kept 0.366 m (usda); ukrtrait: 0.05 to 0.05 m
- Eragrostis superba: kept 1.067 m (usda); austraits: 0.3 to 0.9 m
- Erigeron canadensis: kept 1.524 m (usda); ukrtrait: 0.55 to 0.55 m
- Erigeron strigosus: kept 0.914 m (usda); ukrtrait: 0.55 to 0.55 m
- Eucalyptus camaldulensis: kept 36.576 m (usda); austraits: 5 to 30 m
- Eucalyptus camaldulensis: kept 36.576 m (usda); tallo: 18.5 to 28.6 m
- Eucalyptus robusta: kept 48.768 m (usda); austraits: 25 to 30 m
- Fagopyrum esculentum: kept 0.61 m (usda); austraits: 0.15 to 0.6 m
- Festuca brevipila: kept 0.152 m (usda); ukrtrait: 0.35 to 0.35 m
- Festuca ovina: kept 0.152 m (usda); ukrtrait: 0.4 to 0.4 m
- Festuca rubra: kept 0.61 m (usda); austraits: 0.3 to 0.5 m
- Ficus citrifolia: kept 18.288 m (usda); dantas: 35 to 35 m
- Frangula purshiana: kept 10.668 m (usda); tallo: 3.6 to 4.6 m
- Fraxinus americana: kept 27.432 m (usda); berlin: 17 to 18.4 m
- Gaillardia pulchella: kept 0.61 m (usda); austraits: 0.1 to 0.6 m
- Galium aparine: kept 0.274 m (usda); ukrtrait: 1.25 to 1.25 m
- Galium tinctorium: kept 0.244 m (usda); ukrtrait: 0.475 to 0.475 m
- Galium trifidum: kept 0.244 m (usda); ukrtrait: 0.125 to 0.125 m
- Geum rivale: kept 0.914 m (usda); ukrtrait: 0.475 to 0.475 m
- Gleditsia triacanthos: kept 21.336 m (usda); austraits: 10 to 17.5 m
- Gliricidia sepium: kept 19.812 m (usda); austraits: 3 to 10 m
- Gliricidia sepium: kept 19.812 m (usda); tallo: 10.9 to 13.9 m
- Glyceria striata: kept 1.737 m (usda); ukrtrait: 0.625 to 0.625 m
- Glycine max: kept 0.914 m (usda); ukrtrait: 0.45 to 0.45 m
- Guarea guidonia: kept 3.048 m (usda); dantas: 25 to 25 m
- Guarea guidonia: kept 3.048 m (usda); tallo: 25.2 to 34.5 m
- Hamamelis virginiana: kept 6.096 m (usda); ukrtrait: 3.5 to 3.5 m
- Hedera helix: kept 1.524 m (usda); austraits: 10 to 15 m
- Hedera helix: kept 1.524 m (usda); ukrtrait: 15 to 15 m
- Helianthus annuus: kept 2.743 m (usda); austraits: 0.6 to 2 m
- Helianthus annuus: kept 2.743 m (usda); ukrtrait: 1.75 to 1.75 m
- Helianthus debilis: kept 0.152 m (usda); austraits: 0.3 to 2 m
- Heliotropium curassavicum: kept 0.366 m (usda); austraits: 0.1 to 0.125 m
- Hesperis matronalis: kept 1.372 m (usda); austraits: 0.4 to 1.2 m
- Hesperis matronalis: kept 1.372 m (usda); ukrtrait: 0.85 to 0.85 m
- Heteropogon contortus: kept 0.213 m (usda); austraits: 0.4 to 1 m
- Hippuris vulgaris: kept 0.853 m (usda); ukrtrait: 0.275 to 0.275 m
- Holcus lanatus: kept 1.006 m (usda); austraits: 0.3 to 1 m
- Holcus lanatus: kept 1.006 m (usda); ukrtrait: 0.55 to 0.55 m
- Hydrangea macrophylla: kept 1.219 m (usda); austraits: 1 to 3 m
- Hydrangea macrophylla: kept 1.219 m (usda); ukrtrait: 2.5 to 2.5 m
- Hymenaea courbaril: kept 19.812 m (usda); dantas: 35 to 35 m
- Hypericum calycinum: kept 0.244 m (usda); austraits: 0.8 to 0.8 m
- Hypericum calycinum: kept 0.244 m (usda); ukrtrait: 0.4 to 0.4 m
- Indigofera hirsuta: kept 1.524 m (usda); austraits: 0.2 to 1 m
- Inga laurina: kept 6.096 m (usda); dantas: 20 to 20 m
- Inga vera: kept 14.326 m (usda); dantas: 30 to 30 m
- Juglans regia: kept 18.288 m (usda); austraits: 30 to 30 m
- Juncus articulatus: kept 0.61 m (usda); austraits: 0.2 to 0.6 m
- Juncus articulatus: kept 0.61 m (usda); ukrtrait: 0.35 to 0.35 m
- Juncus bufonius: kept 0.305 m (usda); austraits: 0.03 to 0.3 m
- Juncus bufonius: kept 0.305 m (usda); ukrtrait: 0.165 to 0.165 m
- Juncus castaneus: kept 0.457 m (usda); ukrtrait: 0.2 to 0.2 m
- Juncus effusus: kept 2.012 m (usda); ukrtrait: 0.85 to 0.85 m
- Juncus tenuis: kept 0.457 m (usda); ukrtrait: 0.25 to 0.25 m
- Juncus triglumis: kept 0.244 m (usda); ukrtrait: 0.1 to 0.1 m
- Juniperus chinensis: kept 18.288 m (usda); ukrtrait: 6.5 to 6.5 m
- Juniperus communis: kept 3.048 m (usda); ukrtrait: 5 to 5 m
- Juniperus communis: kept 3.048 m (usda); brot: 6 to 10.5 m
- Kalmia latifolia: kept 1.829 m (usda); tallo: 3.8 to 4.9 m
- Koeleria spicata: kept 0.579 m (usda); austraits: 0.08 to 0.525 m
- Koelreuteria paniculata: kept 13.716 m (usda); ukrtrait: 7.5 to 7.5 m
- Lablab purpureus: kept 1.219 m (usda); austraits: 2 to 2 m
- Lathyrus hirsutus: kept 0.914 m (usda); ukrtrait: 0.35 to 0.35 m
- Ledum palustre: kept 0.152 m (usda); ukrtrait: 0.85 to 0.85 m
- Lemna trisulca: kept 0.091 m (usda); ukrtrait: 0.0075 to 0.0075 m
- Leucaena leucocephala: kept 6.096 m (usda); austraits: 2 to 6 m
- Leucanthemum vulgare: kept 0.396 m (usda); austraits: 0.3 to 0.9 m
- Liquidambar styraciflua: kept 30.48 m (usda); ukrtrait: 17.5 to 17.5 m
- Liquidambar styraciflua: kept 30.48 m (usda); berlin: 12 to 17 m
- Liriodendron tulipifera: kept 36.576 m (usda); ukrtrait: 17.5 to 17.5 m
- Lolium multiflorum: kept 0.762 m (usda); ukrtrait: 0.425 to 0.425 m
- Lolium perenne: kept 1.067 m (usda); austraits: 0.08 to 0.9 m
- Lolium perenne: kept 1.067 m (usda); ukrtrait: 0.4 to 0.4 m
- Lolium rigidum: kept 1.067 m (usda); austraits: 0.3 to 1 m
- Lolium rigidum: kept 1.067 m (usda); ukrtrait: 0.4 to 0.4 m
- Lonicera japonica: kept 0.305 m (usda); austraits: 7 to 10 m
- Lotus corniculatus: kept 0.732 m (usda); austraits: 0.4 to 0.4 m
- Lotus tenuis: kept 0.305 m (usda); austraits: 0.6 to 0.6 m
- Ludwigia palustris: kept 0.061 m (usda); ukrtrait: 0.3 to 0.3 m
- Lupinus albus: kept 1.219 m (usda); austraits: 0.3 to 0.8 m
- Lupinus albus: kept 1.219 m (usda); ukrtrait: 0.5 to 0.5 m
- Lupinus angustifolius: kept 1.219 m (usda); ukrtrait: 0.6 to 0.6 m
- Luzula spicata: kept 0.396 m (usda); ukrtrait: 0.2 to 0.2 m
- Lysimachia maritima: kept 0.274 m (usda); ukrtrait: 0.125 to 0.125 m
- Maclura pomifera: kept 10.668 m (usda); ukrtrait: 4 to 4 m
- Macroptilium atropurpureum: kept 1.219 m (usda); austraits: 5 to 5 m
- Magnolia acuminata: kept 30.48 m (usda); ukrtrait: 17.5 to 17.5 m
- Mahonia aquifolium: kept 2.438 m (usda); ukrtrait: 0.75 to 0.75 m
- Manilkara bidentata: kept 30.48 m (usda); tallo: 42 to 49.7 m
- Medicago lupulina: kept 0.61 m (usda); ukrtrait: 0.375 to 0.375 m
- Medicago polymorpha: kept 0.396 m (usda); austraits: 0.04 to 0.35 m
- Medicago scutellata: kept 0.61 m (usda); ukrtrait: 0.275 to 0.275 m
- Megathyrsus maximus: kept 1.524 m (usda); austraits: 2 to 3 m
- Melilotus indicus: kept 0.762 m (usda); austraits: 0.075 to 0.55 m
- Melilotus officinalis: kept 1.829 m (usda); ukrtrait: 0.65 to 0.65 m
- Mentha arvensis: kept 0.792 m (usda); ukrtrait: 0.375 to 0.375 m
- Mimulus guttatus: kept 0.762 m (usda); ukrtrait: 0.25 to 0.25 m
- Miscanthus sinensis: kept 1.524 m (usda); austraits: 2 to 3 m
- Morus alba: kept 15.24 m (usda); ukrtrait: 7.5 to 7.5 m
- Morus rubra: kept 21.336 m (usda); tallo: 10.9 to 14.5 m
- Myosurus minimus: kept 0.122 m (usda); ukrtrait: 0.06 to 0.06 m
- Najas minor: kept 0.61 m (usda); ukrtrait: 0.15 to 0.15 m
- Oxydendrum arboreum: kept 10.668 m (usda); tallo: 15.5 to 19.6 m
- Oxyria digyna: kept 0.305 m (usda); ukrtrait: 0.175 to 0.175 m
- Pandanus tectorius: kept 3.048 m (usda); austraits: 5 to 8 m
- Panicum miliaceum: kept 0.914 m (usda); ukrtrait: 0.6 to 0.6 m
- Parnassia palustris: kept 0.671 m (usda); ukrtrait: 0.225 to 0.225 m
- Parthenocissus quinquefolia: kept 0.305 m (usda); ukrtrait: 10 to 10 m
- Parthenocissus tricuspidata: kept 0.61 m (usda); ukrtrait: 12 to 12 m
- Paspalum conjugatum: kept 0.914 m (usda); austraits: 0.2 to 1 m
- Paspalum vaginatum: kept 0.03 m (usda); austraits: 0.1 to 0.6 m
- Paulownia tomentosa: kept 21.336 m (usda); ukrtrait: 12.5 to 12.5 m
- Persicaria amphibia: kept 0.03 m (usda); ukrtrait: 0.325 to 0.325 m
- Phacelia tanacetifolia: kept 1.219 m (usda); austraits: 0.2 to 1 m
- Phacelia tanacetifolia: kept 1.219 m (usda); ukrtrait: 0.45 to 0.45 m
- Phalaris aquatica: kept 1.219 m (usda); austraits: 0.3 to 1 m
- Philadelphus microphyllus: kept 4.572 m (usda); ukrtrait: 1 to 1 m
- Phleum pratense: kept 0.914 m (usda); ukrtrait: 0.5 to 0.5 m
- Phragmites australis: kept 3.962 m (usda); austraits: 1 to 3 m
- Phragmites australis: kept 3.962 m (usda); ukrtrait: 2.4 to 2.4 m
- Phyla nodiflora: kept 0.061 m (usda); austraits: 0.3 to 0.3 m
- Picea abies: kept 39.624 m (usda); berlin: 22 to 25 m
- Picea pungens: kept 30.48 m (usda); austraits: 50 to 50 m
- Picea pungens: kept 30.48 m (usda); berlin: 17 to 21 m
- Pictetia aculeata: kept 3.048 m (usda); tallo: 6.1 to 7.6 m
- Pinus banksiana: kept 24.384 m (usda); ukrtrait: 12.5 to 12.5 m
- Pinus contorta: kept 30.175 m (usda); austraits: 20 to 20 m
- Pinus flexilis: kept 20.117 m (usda); tallo: 8.9 to 12.5 m
- Pinus mugo: kept 3.048 m (usda); brot: 15 to 15 m
- Pinus nigra: kept 36.576 m (usda); tallo: 14 to 18.8 m
- Pinus nigra: kept 36.576 m (usda); berlin: 20 to 25 m
- Pinus palustris: kept 36.576 m (usda); tallo: 21.1 to 24.6 m
- Pinus ponderosa: kept 67.97 m (usda); austraits: 20 to 40 m
- Pinus ponderosa: kept 67.97 m (usda); tallo: 28.4 to 35.8 m
- Pinus radiata: kept 36.576 m (usda); ukrtrait: 16 to 16 m
- Pinus strobus: kept 45.72 m (usda); berlin: 22 to 26.8 m
- Pinus thunbergii: kept 7.62 m (usda); tallo: 14.3 to 18.3 m
- Plantago major: kept 0.091 m (usda); austraits: 0.1 to 0.8 m
- Plantago major: kept 0.091 m (usda); ukrtrait: 0.3 to 0.3 m
- Platycladus orientalis: kept 12.192 m (usda); ukrtrait: 7.5 to 7.5 m
- Poa annua: kept 0.091 m (usda); austraits: 0.02 to 0.4 m
- Poa annua: kept 0.091 m (usda); ukrtrait: 0.2 to 0.2 m
- Poa bulbosa: kept 0.457 m (usda); austraits: 0.05 to 0.4 m
- Poa bulbosa: kept 0.457 m (usda); ukrtrait: 0.3 to 0.3 m
- Poa palustris: kept 1.219 m (usda); ukrtrait: 0.65 to 0.65 m
- Polygonum bistorta: kept 0.305 m (usda); ukrtrait: 0.65 to 0.65 m
- Polygonum hydropiper: kept 0.488 m (usda); austraits: 0.6 to 1.1 m
- Polygonum persicaria: kept 0.975 m (usda); austraits: 0.4 to 0.6 m
- Polygonum viviparum: kept 0.305 m (usda); ukrtrait: 0.65 to 0.65 m
- Populus alba: kept 30.48 m (usda); austraits: 3 to 20 m
- Populus deltoides: kept 57.912 m (usda); ukrtrait: 30 to 30 m
- Populus nigra: kept 57.912 m (usda); austraits: 10 to 30 m
- Populus nigra: kept 57.912 m (usda); ukrtrait: 25 to 25 m
- Populus nigra: kept 57.912 m (usda); tallo: 26.5 to 32.6 m
- Populus nigra: kept 57.912 m (usda); berlin: 30 to 35 m
- Prunella vulgaris: kept 0.457 m (usda); ukrtrait: 0.29 to 0.29 m
- Prunus padus: kept 9.144 m (usda); ukrtrait: 6 to 6 m
- Prunus padus: kept 9.144 m (usda); berlin: 15 to 18 m
- Prunus serotina: kept 24.384 m (usda); ukrtrait: 6.5 to 6.5 m
- Prunus virginiana: kept 7.62 m (usda); ukrtrait: 4 to 4 m
- Psathyrostachys juncea: kept 0.914 m (usda); ukrtrait: 0.475 to 0.475 m
- Pseudotsuga menziesii: kept 60.96 m (usda); ukrtrait: 35 to 35 m
- Pseudotsuga menziesii: kept 60.96 m (usda); tallo: 26.3 to 42.6 m
- Pseudotsuga menziesii: kept 60.96 m (usda); berlin: 25 to 30 m
- Ptelea trifoliata: kept 7.62 m (usda); ukrtrait: 2.25 to 2.25 m
- Pteridium aquilinum: kept 2.012 m (usda); ukrtrait: 0.75 to 0.75 m
- Punica granatum: kept 6.096 m (usda); ukrtrait: 4 to 4 m
- Pyrus communis: kept 15.24 m (usda); austraits: 5 to 10 m
- Pyrus communis: kept 15.24 m (usda); ukrtrait: 25 to 25 m
- Pyrus communis: kept 15.24 m (usda); tallo: 7 to 9.4 m
- Quercus douglasii: kept 18.288 m (usda); tallo: 10.2 to 11.3 m
- Quercus marilandica: kept 7.62 m (usda); tallo: 9.3 to 14.3 m
- Quercus palustris: kept 30.48 m (usda); austraits: 20 to 20 m
- Quercus palustris: kept 30.48 m (usda); ukrtrait: 17.5 to 17.5 m
- Ranunculus repens: kept 0.61 m (usda); austraits: 0.15 to 0.55 m
- Ranunculus repens: kept 0.61 m (usda); ukrtrait: 0.35 to 0.35 m
- Ranunculus sceleratus: kept 0.61 m (usda); ukrtrait: 0.4 to 0.4 m
- Ribes aureum: kept 3.048 m (usda); ukrtrait: 1.75 to 1.75 m
- Ribes sanguineum: kept 3.658 m (usda); ukrtrait: 2 to 2 m
- Robinia neomexicana: kept 7.62 m (usda); ukrtrait: 2 to 2 m
- Rorippa sylvestris: kept 0.213 m (usda); austraits: 0.8 to 0.8 m
- Rorippa sylvestris: kept 0.213 m (usda); ukrtrait: 0.35 to 0.35 m
- Rosa rubiginosa: kept 3.048 m (usda); ukrtrait: 1.5 to 1.5 m
- Rosa rugosa: kept 1.524 m (usda); ukrtrait: 1 to 1 m
- Rudbeckia laciniata: kept 2.499 m (usda); ukrtrait: 1.25 to 1.25 m
- Rumex maritimus: kept 0.61 m (usda); ukrtrait: 0.3 to 0.3 m
- Ruppia maritima: kept 0.061 m (usda); ukrtrait: 0.15 to 0.15 m
- Saccharum officinarum: kept 3.658 m (usda); austraits: 6 to 6 m
- Sagittaria platyphylla: kept 0.914 m (usda); ukrtrait: 0.4 to 0.4 m
- Salix nigra: kept 30.48 m (usda); austraits: 20 to 20 m
- Salix pentandra: kept 18.288 m (usda); ukrtrait: 9 to 9 m
- Salix reticulata: kept 0.061 m (usda); ukrtrait: 3.5 to 3.5 m
- Salvia rosmarinus: kept 1.524 m (usda); austraits: 1 to 1 m
- Salvia rosmarinus: kept 1.524 m (usda); ukrtrait: 0.85 to 0.85 m
- Schinus terebinthifolia: kept 9.144 m (usda); austraits: 1 to 7 m
- Schoenoplectus tabernaemontani: kept 2.743 m (usda); austraits: 0.8 to 2 m
- Senecio vulgaris: kept 0.457 m (usda); austraits: 0.1 to 0.5 m
- Senecio vulgaris: kept 0.457 m (usda); ukrtrait: 0.225 to 0.225 m
- Sequoia sempervirens: kept 76.2 m (usda); ukrtrait: 22.5 to 22.5 m
- Sequoiadendron giganteum: kept 60.96 m (usda); ukrtrait: 22.5 to 22.5 m
- Serenoa repens: kept 2.134 m (usda); palmtraits: 7.5 to 7.5 m
- Sesbania cannabina: kept 0.914 m (usda); austraits: 1 to 3 m
- Setaria italica: kept 1.524 m (usda); austraits: 0.45 to 1.5 m
- Setaria italica: kept 1.524 m (usda); ukrtrait: 0.75 to 0.75 m
- Setaria pumila: kept 0.914 m (usda); ukrtrait: 0.325 to 0.325 m
- Solanum melongena: kept 1.219 m (usda); ukrtrait: 0.45 to 0.45 m
- Solidago gigantea: kept 2.499 m (usda); ukrtrait: 0.85 to 0.85 m
- Sorbus aucuparia: kept 12.192 m (usda); tallo: 19 to 24 m
- Sorghastrum nutans: kept 1.829 m (usda); austraits: 0.1 to 1.3 m
- Sorghum bicolor: kept 1.219 m (usda); ukrtrait: 2.5 to 2.5 m
- Spiraea alba: kept 0.914 m (usda); ukrtrait: 1.5 to 1.5 m
- Spondias mombin: kept 13.716 m (usda); tallo: 32.3 to 35 m
- Sporobolus virginicus: kept 0.61 m (usda); austraits: 0.1 to 0.5 m
- Stellaria longifolia: kept 0.457 m (usda); ukrtrait: 0.15 to 0.15 m
- Swietenia mahagoni: kept 18.288 m (usda); tallo: 8.4 to 9.2 m
- Symphoricarpos orbiculatus: kept 0.61 m (usda); austraits: 2 to 2 m
- Taxodium distichum: kept 30.48 m (usda); ukrtrait: 15 to 15 m
- Taxus baccata: kept 12.192 m (usda); ukrtrait: 22.5 to 22.5 m
- Terminalia catappa: kept 13.716 m (usda); austraits: 15 to 40 m
- Terminalia catappa: kept 13.716 m (usda); dantas: 35 to 35 m
- Thespesia populnea: kept 9.144 m (usda); dantas: 5 to 5 m
- Thuja plicata: kept 45.72 m (usda); ukrtrait: 15 to 15 m
- Tragopogon porrifolius: kept 1.372 m (usda); austraits: 0.3 to 1.225 m
- Tragopogon pratensis: kept 1.219 m (usda); ukrtrait: 0.75 to 0.75 m
- Trichilia hirta: kept 7.62 m (usda); dantas: 12 to 12 m
- Trifolium ambiguum: kept 0.457 m (usda); ukrtrait: 0.25 to 0.25 m
- Trifolium fragiferum: kept 0.152 m (usda); ukrtrait: 0.25 to 0.25 m
- Trifolium hirtum: kept 0.305 m (usda); ukrtrait: 0.15 to 0.15 m
- Trifolium hybridum: kept 0.61 m (usda); austraits: 0.4 to 0.4 m
- Trifolium hybridum: kept 0.61 m (usda); ukrtrait: 0.375 to 0.375 m
- Trifolium pratense: kept 0.61 m (usda); ukrtrait: 0.35 to 0.35 m
- Trifolium subterraneum: kept 0.152 m (usda); austraits: 0.35 to 0.35 m
- Typha latifolia: kept 1.524 m (usda); austraits: 3 to 3 m
- Ulmus alata: kept 19.812 m (usda); tallo: 10.4 to 15.7 m
- Ulmus americana: kept 36.576 m (usda); tallo: 15.8 to 20.2 m
- Ulmus crassifolia: kept 27.432 m (usda); tallo: 9.4 to 11.6 m
- Ulmus pumila: kept 21.336 m (usda); ukrtrait: 14 to 14 m
- Urochloa brizantha: kept 0.61 m (usda); austraits: 2 to 2 m
- Urochloa ramosa: kept 0.914 m (usda); austraits: 0.1 to 0.6 m
- Utricularia minor: kept 0.061 m (usda); ukrtrait: 0.15 to 0.15 m
- Vaccinium arboreum: kept 8.534 m (usda); tallo: 3.5 to 4.9 m
- Vicia benghalensis: kept 0.305 m (usda); austraits: 0.4 to 3 m
- Vicia cracca: kept 0.457 m (usda); ukrtrait: 0.75 to 0.75 m
- Vicia sativa: kept 1.219 m (usda); ukrtrait: 0.55 to 0.55 m
- Vicia sativa: kept 1.219 m (usda); brot: 0.6 to 0.6 m
- Vicia villosa: kept 0.457 m (usda); austraits: 0.3 to 2 m
- Vinca minor: kept 0.091 m (usda); ukrtrait: 0.45 to 0.45 m
- Vitis vulpina: kept 25.298 m (usda); ukrtrait: 10 to 10 m
- Xanthocyparis nootkatensis: kept 22.86 m (usda); ukrtrait: 13 to 13 m
- Yucca aloifolia: kept 4.572 m (usda); austraits: 1.5 to 1.6 m
- Zizania aquatica: kept 2.987 m (usda); ukrtrait: 1.75 to 1.75 m
- Carpinus betulus: kept 11 m (ukrtrait); tallo: 25 to 29.6 m
- Carpinus betulus: kept 11 m (ukrtrait); berlin: 19 to 25 m
- Acer campestre: kept 15 m (ukrtrait); tallo: 21.9 to 25.1 m
- Fraxinus excelsior: kept 22.5 m (ukrtrait); tallo: 33.3 to 38.3 m
- Capsicum annuum: kept 0.525 m (ukrtrait); austraits: 2 to 2 m
- Prunus avium: kept 17.5 m (ukrtrait); tallo: 24.9 to 30 m
- Linum usitatissimum: kept 0.9 m (ukrtrait); austraits: 0.3 to 0.8 m
- Crataegus laevigata: kept 3 m (ukrtrait); berlin: 8.9 to 12 m
- Ulmus laevis: kept 17.5 m (ukrtrait); berlin: 25 to 30 m
- Styphnolobium japonicum: kept 10 m (ukrtrait); berlin: 19 to 24 m
- Populus simonii: kept 11 m (ukrtrait); berlin: 25 to 27 m
- Populus tremula: kept 20 m (ukrtrait); austraits: 10 to 10 m
- Sesamum indicum: kept 0.95 m (ukrtrait); austraits: 1.7 to 1.7 m
- … and 194 more

### Kew IDs put right

18 of USDA's plants had the Kew ID of another plant, and where it is native from it. Each has its own now, by WCVP; its name and GUID are as they were. Whether USDA's values are its own is the next section's.

- **Acer floridanum**: 1892-2 (Acer saccharinum) to 1772-2 (Acer floridanum). (Chapm.) Pax, USDA's southern sugar maple; Rössig's Acer floridanum is the silver maple, another entry.
  - `native_regions`: Eastern Canada, North-Central U.S.A., Northeastern U.S.A., South-Central U.S.A., Southeastern U.S.A.; now Mexico, North-Central U.S.A., South-Central U.S.A., Southeastern U.S.A.
- **Acer tataricum**: 77249729-1 (Acer tataricum subsp. ginnala) to 781526-1 (Acer tataricum). WCVP accepts Acer tataricum; the ID was of USDA's name for it, Acer ginnala.
  - `native`: Temperate Asia; now Europe, Temperate Asia
  - `native_regions`: China, Eastern Asia, Russian Far East; now Caucasus, Central Asia, China, Eastern Asia, Eastern Europe, Middle Europe, Russian Far East, Siberia, Southeastern Europe, Western Asia
- **Acorus calamus**: 84002-1 (Acorus americanus) to 84009-1 (Acorus calamus). WCVP accepts Acorus calamus; the ID was of USDA's name for it, Acorus americanus.
  - `native`: Northern America, Temperate Asia; now Temperate Asia
  - `native_regions`: China, Eastern Canada, Mongolia, North-Central U.S.A., Northeastern U.S.A., Northwestern U.S.A., Russian Far East, Siberia, Subarctic America, Western Canada; now Central Asia
  - `habit`: aquatic; now perennial
- **Arctostaphylos uva-ursi**: 17976-2 (Arctous alpina) to 1024084-2 (Arctostaphylos uva-ursi). WCVP accepts Arctostaphylos uva-ursi; the ID was of USDA's name for it, Arctostaphylos alpina.
  - `native_regions`: Central Asia, China, Eastern Asia, Eastern Canada, Eastern Europe, Middle Europe, Mongolia, Northeastern U.S.A., Northern Europe, Russian Far East, Siberia, Southeastern Europe, Southwestern Europe, Subarctic America, Western Canada; now Eastern Canada, Eastern Europe, Middle Europe, Mongolia, North-Central U.S.A., Northeastern U.S.A., Northern Europe, Northwestern U.S.A., Russian Far East, Siberia, South-Central U.S.A., Southeastern Europe, Southeastern U.S.A., Southwestern Europe, Southwestern U.S.A., Subarctic America, Western Canada
- **Arnica griscomii**: 955198-1 (Arnica griscomii subsp. frigida) to 272677-2 (Arnica griscomii). WCVP accepts Arnica griscomii; the ID was of USDA's name for it, Arnica frigida.
  - `native_regions`: Russian Far East, Siberia, Subarctic America, Western Canada; now Eastern Canada, Russian Far East, Siberia, Subarctic America, Western Canada
- **Atriplex gardneri**: 272930-2 (Atriplex gardneri var. falcata) to 163814-1 (Atriplex gardneri). WCVP accepts Atriplex gardneri; the ID was of USDA's name for it, Atriplex falcata.
  - `native_regions`: Northwestern U.S.A., Southwestern U.S.A.; now North-Central U.S.A., Northwestern U.S.A., South-Central U.S.A., Southwestern U.S.A., Western Canada
- **Bidens coronata**: 184711-1 (Bidens alba) to 32645-2 (Bidens trichosperma). Britton's, as GBIF has it; Colla's is Bidens alba.
  - `native`: Northern America, Southern America; now Northern America
  - `native_regions`: Caribbean, Central America, Eastern Canada, Mexico, North-Central U.S.A., Northeastern U.S.A., Northern South America, South-Central U.S.A., Southeastern U.S.A., Southern South America, Southwestern U.S.A., Western South America; now Eastern Canada, North-Central U.S.A., Northeastern U.S.A., Southeastern U.S.A.
- **Capparis spinosa**: 146755-1 (Capparis sandwichiana) to 146789-1 (Capparis spinosa). WCVP accepts Capparis spinosa; the ID was of USDA's name for it, Capparis sandwichiana.
  - `native`: Pacific; now Africa, Europe, Pacific, Temperate Asia, Tropical Asia
  - `native_regions`: North-Central Pacific; now Arabian Peninsula, Caucasus, Central Asia, China, Eastern Europe, Indian Subcontinent, Malesia, Mongolia, Northeast Tropical Africa, Northern Africa, Northwestern Pacific, Papuasia, South-Central Pacific, Southeastern Europe, Southwestern Europe, Southwestern Pacific, Western Asia
  - `habit`: tree_oval; now shrub_dwarf
- **Carex filifolia**: 46179-2 (Carex filifolia var. erostrata) to 30335435-2 (Carex filifolia). WCVP accepts Carex filifolia; the ID was of USDA's name for it, Carex exserta.
  - `native_regions`: Northwestern U.S.A., Southwestern U.S.A.; now North-Central U.S.A., Northwestern U.S.A., South-Central U.S.A., Southwestern U.S.A., Subarctic America, Western Canada
- **Carex kelloggii**: 77173382-1 (Carex kelloggii var. kelloggii) to 274075-2 (Carex kelloggii). WCVP accepts Carex kelloggii; the ID was of USDA's name for it, Carex lenticularis var. lipocarpa.
- **Eriogonum crosbyae**: 276750-2 (Eriogonum capistratum) to 94842-2 (Eriogonum crosbyae). WCVP accepts Eriogonum crosbyae; the ID was of USDA's name for it, Eriogonum capistratum.
  - `native_regions`: Northwestern U.S.A.; now Northwestern U.S.A., Southwestern U.S.A.
- **Holodiscus australis**: 1027403-2 (Holodiscus discolor) to 725644-1 (Holodiscus australis). WCVP accepts Holodiscus australis; the ID was of USDA's name for it, Holodiscus dumosus.
  - `native_regions`: Mexico, Northwestern U.S.A., South-Central U.S.A., Southwestern U.S.A., Western Canada; now Mexico, Northwestern U.S.A., South-Central U.S.A., Southwestern U.S.A.
- **Juniperus rigida**: 77078637-1 (Juniperus rigida var. conferta) to 262335-1 (Juniperus rigida). WCVP accepts Juniperus rigida; the ID was of USDA's name for it, Juniperus conferta.
  - `native_regions`: Eastern Asia, Russian Far East; now China, Eastern Asia, Russian Far East
  - `habit`: shrub_dwarf; now shrub
- **Rhododendron columbianum**: 941273-1 (Rhododendron neoglandulosum) to 947975-1 (Rhododendron columbianum). WCVP accepts Rhododendron columbianum; the ID was of USDA's name for it, Ledum glandulosum.
  - `habit`: shrub_dwarf; now shrub
- **Rubus laciniatus**: 740982-1 (Rubus ulmifolius) to 738594-1 (Rubus nemoralis). Willdenow's, as GBIF has it; Tollard's is Rubus ulmifolius.
  - `native`: Africa, Europe; now Europe
  - `native_regions`: Middle Europe, Northern Africa, Northern Europe, Southeastern Europe, Southwestern Europe; now Middle Europe, Northern Europe
- **Schedonorus arundinaceus**: 421150-1 (Scolochloa festucacea) to 973267-1 (Lolium arundinaceum). (Schreb.) Dumort., USDA's tall fescue; Roemer and Schultes's is Scolochloa festucacea, another entry.
  - `native`: Europe, Northern America, Temperate Asia; now Africa, Europe, Temperate Asia, Tropical Asia
  - `native_regions`: Caucasus, Central Asia, China, Eastern Europe, Mongolia, North-Central U.S.A., Northern Europe, Northwestern U.S.A., Siberia, Subarctic America, Western Asia, Western Canada; now Caucasus, Central Asia, China, Eastern Europe, Indian Subcontinent, Macaronesia, Middle Europe, Northern Africa, Northern Europe, Siberia, Southeastern Europe, Southwestern Europe, Western Asia
- **Taxodium distichum**: 77189703-1 (Taxodium distichum var. imbricarium) to 30052311-2 (Taxodium distichum). WCVP accepts Taxodium distichum; the ID was of USDA's name for it, Taxodium ascendens.
  - `native`: Northern America; now Northern America, Southern America
  - `native_regions`: Southeastern U.S.A.; now Central America, Mexico, North-Central U.S.A., Northeastern U.S.A., South-Central U.S.A., Southeastern U.S.A.
- **Vitex trifolia**: 162839-3 (Vitex trifolia var. trifolia) to 866039-1 (Vitex trifolia). WCVP accepts Vitex trifolia; the ID was of USDA's name for it, Vitex trifolia var. variegata.

### Whose values USDA's are

GBIF puts 212 of USDA's older names under the name an entry has. By WCVP, 202 are the entry's own species or a variety of it, and USDA's values are kept; 9 are another species, and nothing of USDA's is kept: those entries are made anew from the other sources; and of 1 WCVP says nothing.

Another species' values, dropped:

- **Abelia chinensis**: USDA's values were of Abelia ×grandiflora [chinensis × uniflora], by WCVP Abelia × grandiflora. Its Kew ID was not among those put right: it had none, and has none still.
  - now none: `mature_height`, `leaf`, `growth_rate`, `water_need`, `min_temp_c`, `light`, `soil`, `ph`, `foliage_color`, `flower_color`, `bloom`
  - now by another source: `habit` shrub (wcvp; was shrub)
  - English name: glossy abelia; now none
- **Achnatherum calamagrostis**: USDA's values were of Calamagrostis stricta ssp. stricta, by WCVP Calamagrostis stricta. Its Kew ID was not among those put right: it had none, and has none still.
  - now none: `mature_height`, `leaf`, `growth_rate`, `water_need`, `min_temp_c`, `light`, `soil`, `ph`, `foliage_color`, `bloom`
  - now by another source: `habit` grass (wcvp; was grass)
  - English name: slimstem reedgrass; now none
- **Acorus calamus**: USDA's values were of Acorus americanus, by WCVP Acorus americanus.
  - now none: `leaf`, `growth_rate`, `water_need`, `min_temp_c`, `light`, `soil`, `ph`, `foliage_color`
  - now by another source: `mature_height` 1000, 1000 (ukrtrait; was 1189, 1189); `bloom` 6, 7 (ukrtrait; was 5)
  - English name: sweetflag; now calamus
- **Arctostaphylos uva-ursi**: USDA's values were of Arctostaphylos alpina, by WCVP Arctous alpina. Not certain: WCVP also has an illegitimate name of that spelling, which is this species'; the good name is gone by, and an empty value is better than a wrong one.
  - now none: `leaf`, `growth_rate`, `min_temp_c`, `light`, `soil`, `ph`, `foliage_color`, `bloom`
  - now by another source: `mature_height` 650, 650 (ukrtrait; was 152, 152); `habit` shrub_dwarf (wcvp; was shrub_dwarf)
  - English name: alpine bearberry; now kinnikinnick
- **Capparis spinosa**: USDA's values were of Capparis sandwichiana, by WCVP Capparis sandwichiana.
  - now none: `leaf`, `growth_rate`, `min_temp_c`, `light`, `ph`
  - now by another source: `mature_height` 300, 2500 (austraits; was 6096, 6096)
  - English name: native caper; now caper
- **Elymus violaceus**: USDA's values were of Elymus trachycaulus ssp. trachycaulus, by WCVP Elymus trachycaulus subsp. trachycaulus. Its Kew ID was not among those put right: it had none, and has none still.
  - now none: `mature_height`, `leaf`, `growth_rate`, `water_need`, `min_temp_c`, `light`, `soil`, `ph`, `foliage_color`, `bloom`
  - now by another source: `habit` grass (wcvp; was grass)
  - English name: slender wheatgrass; now none
- **Eriogonum crosbyae**: USDA's values were of Eriogonum capistratum, by WCVP Eriogonum capistratum.
  - now none: `mature_height`, `leaf`, `growth_rate`, `water_need`, `min_temp_c`, `light`, `soil`, `ph`, `foliage_color`, `flower_color`, `bloom`
  - now by another source: `habit` shrub_dwarf (wcvp; was groundcover)
  - English name: hidden buckwheat; now Crosby's buckwheat
- **Holodiscus australis**: USDA's values were of Holodiscus dumosus, by WCVP Holodiscus discolor. Not certain: WCVP also has an illegitimate name of that spelling, which is this species'; the good name is gone by, and an empty value is better than a wrong one.
  - now none: `mature_height`, `leaf`, `growth_rate`, `water_need`, `min_temp_c`, `light`, `soil`, `ph`, `foliage_color`, `flower_color`, `bloom`
  - now by another source: `habit` shrub (wcvp; was shrub)
  - English name: rockspirea; now none
- **Rhododendron columbianum**: USDA's values were of Ledum glandulosum, by WCVP Rhododendron neoglandulosum.
  - now none: `mature_height`, `leaf`, `growth_rate`, `water_need`, `min_temp_c`, `light`, `soil`, `ph`, `foliage_color`, `flower_color`, `bloom`
  - now by another source: nothing
  - English name: western Labrador tea; now none

Kept, of the entries whose Kew ID was put right for USDA's older name:

- Acer tataricum: USDA's values are of Acer ginnala, by WCVP Acer tataricum subsp. ginnala: the same species
- Arnica griscomii: USDA's values are of Arnica frigida, by WCVP Arnica griscomii subsp. frigida: the same species
- Atriplex gardneri: USDA's values are of Atriplex falcata, by WCVP Atriplex gardneri var. falcata: the same species
- Carex filifolia: USDA's values are of Carex exserta, by WCVP Carex filifolia var. erostrata: the same species
- Carex kelloggii: USDA's values are of Carex lenticularis var. lipocarpa, by WCVP Carex kelloggii var. kelloggii: the same species
- Juniperus rigida: USDA's values are of Juniperus conferta, by WCVP Juniperus rigida var. conferta: the same species
- Taxodium distichum: USDA's values are of Taxodium ascendens, by WCVP Taxodium distichum var. imbricarium: the same species
- Vitex trifolia: USDA's values are of Vitex trifolia var. variegata, by WCVP Vitex trifolia var. trifolia: the same species

USDA has a row of its own for Acorus calamus, Arctostaphylos uva-ursi, Atriplex gardneri, Carex filifolia, Taxodium distichum, left out when it was read as the second of one accepted name. `usda.json.gz` kept those rows' names and not their values, so they are not here; a new reading of USDA's service would bring them.


Not known, and kept as GBIF has them:

- Magnolia soulangeana: USDA's Magnolia ×soulangiana [denudata × liliifolia]

### Heights of floras against vouchers

Of the plants whose height is AusTraits' floras', 525 have ten heights or more noted by collectors of herbarium specimens too, which are not used but as a check: 516 agree within three times (the floras' tallest against the vouchers' 95th percentile). To look at:

- Gossypium barbadense: to 1.5 m; vouchers 4.5 m (30)
- Proboscidea louisianica: to 0.4 m; vouchers 1.3 m (10)
- Acacia lasiocalyx: to 3.5 m; vouchers 12 m (12)
- Acaena novae-zelandiae: to 0.1 m; vouchers 0.3 m (22)
- Eustrephus latifolius: to 5 m; vouchers 1.5 m (10)
- Gahnia aspera: to 0.4 m; vouchers 1.5 m (111)
- Grona varians: to 0.1 m; vouchers 0.47 m (14)
- Maekawaea rhytidophylla: to 0.125 m; vouchers 1 m (17)
- Nephrolepis biserrata: to 1 m; vouchers 3.3 m (18)

### Spreads to look at

Plants whose spread is under a fifth of their height, or over one and a half times it.

- Abies balsamea: 18.288 to 18.288 m tall (usda), 2.3 to 3.6 m wide (tallo)
- Abies lasiocarpa: 27.432 to 27.432 m tall (usda), 3 to 4 m wide (tallo)
- Abies sibirica: 17.5 to 17.5 m tall (ukrtrait), 2 to 2.8 m wide (tallo)
- Eucalyptus globulus: 48.768 to 48.768 m tall (usda), 5 to 8.5 m wide (tallo)
- Picea engelmannii: 36.576 to 36.576 m tall (usda), 4.3 to 5.2 m wide (tallo)
- Picea mariana: 19.812 to 19.812 m tall (usda), 2.1 to 3.8 m wide (tallo)
- Pinus contorta: 30.175 to 30.175 m tall (usda), 3 to 5.5 m wide (tallo)
- Pinus radiata: 36.576 to 36.576 m tall (usda), 5 to 7.5 m wide (tallo)
- Pinus strobus: 45.72 to 45.72 m tall (usda), 6.6 to 10.6 m wide (tallo)
- Pseudotsuga menziesii: 60.96 to 60.96 m tall (usda), 7.2 to 12.1 m wide (tallo)
- Quercus macranthera: 15 to 15 m tall (ukrtrait), 2 to 3.1 m wide (tallo)

## Left out, and why

### Of the world's plants a source gives a height of

| Why | Plants |
|---|---:|
| fewer than 5 living specimens in gardens, by GBIF | 17203 |
| fewer than 20 living specimens in gardens, by GBIF, and native to no region short of 200 plants | 3749 |
| GBIF and WCVP mean two plants by its name | 189 |
| no habit: neither WCVP nor AusTraits nor UkrTrait says how it grows | 30 |
| no height that can be so: under 10 mm or over 150 m, a tree lower than 3 m, trees measured of what is no tree, or how long a stem that is no climber's grows | 25 |

### Most held by gardens, with no height in any source read

Species, with their living specimens by GBIF: what an open source of heights would add first.

Triticum turgidum (53770), Lathyrus oleraceus (32716), Eleusine coracana (14320), Oryza glaberrima (6842), Cucumis sativus (6242), Ipomoea batatas (5798), Ferocactus viridescens (5297), Cucumis melo (4744), Phaseolus lunatus (4655), Agave shawii (4256), Pyrus calleryana (3857), Vigna angularis (3748), Vigna subterranea (3244), Dudleya brittonii (3125), Cochemiea dioica (3013), Cucurbita moschata (2897), Cucurbita pepo (2814), Bergerocactus emoryi (2357), Dudleya attenuata (2041), Citrullus lanatus (2017), Triticum monococcum (1995), Cucurbita maxima (1962), Aegilops tauschii (1502), Tilia europaea (1485), Chenopodium quinoa (1438), Rubus fruticosus (1426), Solanum aethiopicum (1340), Cucurbita ficifolia (1329), Medicago doliata (1305), Capsicum chinense (1259), Quercus conferta (1212), Centrosema molle (1182), Solanum pimpinellifolium (1111), Digitaria exilis (1084), Psophocarpus tetragonolobus (1063), Commiphora africana (1048), Lagenaria siceraria (971), Rosa mollis (949), Solanum brevicaule (938), Capsicum baccatum (915), Dioscorea alata (904), Convolvulus arvensis (797), Dioscorea cayenensis (796), Oxalis tuberosa (779), Ullucus tuberosus (731), Brassica carinata (725), Jacobaea vulgaris (721), Cortaderia jubata (715), Rumex acetosa (711), Panicum sumatrense (693), Solanum acaule (683), Vigna vexillata (633), Prunus sargentii (623), Vigna umbellata (601), Pithecellobium dulce (593), Crataegus persimilis (593), Asarum europaeum (578), Amelanchier lamarckii (571), Triticum urartu (566), Oryza barthii (564), Solanum macrocarpon (549), Phaseolus acutifolius (534), Malus tschonoskii (518), Desmodium gangeticum (517), Lotus pedunculatus (511), Phaseolus dumosus (500), Durio zibethinus (496), Medicago sphaerocarpos (486), Eugenia biflora (485), Araucaria araucana (482), Capsicum pubescens (482), Streptocarpus ionanthus (480), Centrosema virginianum (479), Solanum ajanhuiri (475), Medicago rotata (473), Medicago laciniata (470), Sesbania sesban (470), Vigna minima (470), Pyrus salicifolia (460), Calopogonium mucunoides (459), Elymus dahuricus (459), Grona barbata (457), Galactia striata (452), Brachystegia tamarindoides (448), Passiflora tripartita (444), Neustanthus phaseoloides (443), Lannea schimperi (442), Medicago murex (437), Medicago rugosa (436), Paeonia lactiflora (434), Abelmoschus caillei (431), Triticum timopheevii (430), Medicago turbinata (430), Trifolium purpureum (420), Prunus serrula (411), Aegilops speltoides (410), Oryza longistaminata (402), Eragrostis tef (401), Solanum peruvianum (400), Centrosema macrocarpum (396), Centrosema pubescens (390), Stylosanthes capitata (389), Sarracenia oreophila (383), Trifolium argutum (381), Medicago constricta (373), Trifolium tembense (367), Luffa acutangula (365), Solanum habrochaites (357), Selaginella kraussiana (353), Dasiphora fruticosa (351), Arum maculatum (347), Medicago radiata (340), Teramnus uncinatus (336), Centrosema brasilianum (333), Tetradium daniellii (329), Solanum demissum (328), Swinglea glutinosa (328), Arracacia xanthorrhiza (327), Symphyotrichum lateriflorum (327), Prumnopitys andina (326), Lactuca virosa (326), Solanum candolleanum (326), Cercidiphyllum japonicum (325), Sphenostylis stenocarpa (322), Hosta sieboldiana (322), Vicia articulata (319), Oryza officinalis (319), Cytisus proliferus (316), Fitzroya cupressoides (315), Solanum bukasovii (315), Berberis glaucocarpa (314), Nephelium lappaceum (314), Stylosanthes fruticosa (313), Lafoensia acuminata (309), Lupinus mutabilis (304), Teramnus labialis (303), Tropaeolum tuberosum (299), Lathyrus ochrus (297), Astragalus hamosus (289), Albizia antunesiana (287), Solanum chacoense (284), Trifolium pilulare (284), Lathyrus inconspicuus (283), Citrus reticulata (282), Crambe hispanica (282), Myrcianthes leucoxyla (280), Maianthemum canadense (279), Momordica charantia (278), Vasconcellea quercifolia (278), Anthyllis circinnata (278).

### Of USDA's plants

| Why | Plants |
|---|---:|
| no habit: neither a WCVP life form nor a USDA shape says what it is | 114 |
| no mature height in any source | 106 |
| a second USDA row of the same accepted name | 17 |
| not a species | 2 |
| no accepted name in GBIF or WCVP | 2 |

<details><summary>Each one</summary>

- Acacia koaia: a second USDA row of the same accepted name
- Acorus calamus: a second USDA row of the same accepted name
- Agoseris aurantiaca: no habit: neither a WCVP life form nor a USDA shape says what it is
- Agoseris glauca: no habit: neither a WCVP life form nor a USDA shape says what it is
- Agoseris grandiflora: no habit: neither a WCVP life form nor a USDA shape says what it is
- Agropyron cristatum: no mature height in any source
- Alnus viridis ssp. sinuata: a second USDA row of the same accepted name
- Ambrosia dumosa: no habit: neither a WCVP life form nor a USDA shape says what it is
- Amelanchier utahensis var. utahensis: a second USDA row of the same accepted name
- Antennaria anaphaloides: no habit: neither a WCVP life form nor a USDA shape says what it is
- Antennaria corymbosa: no habit: neither a WCVP life form nor a USDA shape says what it is
- Antennaria dimorpha: no habit: neither a WCVP life form nor a USDA shape says what it is
- Antennaria luzuloides: no habit: neither a WCVP life form nor a USDA shape says what it is
- Antennaria microphylla: no habit: neither a WCVP life form nor a USDA shape says what it is
- Antennaria neglecta: no habit: neither a WCVP life form nor a USDA shape says what it is
- Arabis ×divaricarpa [drummondii × holboellii]: no habit: neither a WCVP life form nor a USDA shape says what it is
- Arachis hagenbeckii: no mature height in any source
- Arctostaphylos uva-ursi: a second USDA row of the same accepted name
- Argemone pleiacantha ssp. pinnatisecta: no habit: neither a WCVP life form nor a USDA shape says what it is
- Arnica amplexicaulis: no habit: neither a WCVP life form nor a USDA shape says what it is
- Arnica chamissonis: no habit: neither a WCVP life form nor a USDA shape says what it is
- Arnica cordifolia: no habit: neither a WCVP life form nor a USDA shape says what it is
- Arnica fulgens: no habit: neither a WCVP life form nor a USDA shape says what it is
- Arnica longifolia: no habit: neither a WCVP life form nor a USDA shape says what it is
- Arnica mollis: no habit: neither a WCVP life form nor a USDA shape says what it is
- Arnica ×diversifolia [amplexicaulis or mollis × cordifolia or latifolia]: no habit: neither a WCVP life form nor a USDA shape says what it is
- Artemisia arbuscula: no habit: neither a WCVP life form nor a USDA shape says what it is
- Artemisia cana: no habit: neither a WCVP life form nor a USDA shape says what it is
- Artemisia rigida: no habit: neither a WCVP life form nor a USDA shape says what it is
- Atriplex gardneri: a second USDA row of the same accepted name
- Atriplex semibaccata: no mature height in any source
- Atriplex ×aptera [canescens × nutallii]: no mature height in any source
- Balsamorhiza careyana: no habit: neither a WCVP life form nor a USDA shape says what it is
- Balsamorhiza hookeri var. hirsuta: a second USDA row of the same accepted name
- Balsamorhiza sagittata: no habit: neither a WCVP life form nor a USDA shape says what it is
- Balsamorhiza serrata: no habit: neither a WCVP life form nor a USDA shape says what it is
- Bassia prostrata: no mature height in any source
- Beckmannia syzigachne: no mature height in any source
- Berlandiera lyrata: no habit: neither a WCVP life form nor a USDA shape says what it is
- Bidens mitis: no habit: neither a WCVP life form nor a USDA shape says what it is
- Bothriochloa ischaemum var. songarica: no mature height in any source
- Brassica juncea: no habit: neither a WCVP life form nor a USDA shape says what it is
- Bromus biebersteinii: no mature height in any source
- Cabomba caroliniana: no mature height in any source
- Callitriche hermaphroditica: no mature height in any source
- Callitriche heterophylla: no mature height in any source
- Canadanthus modestus: no habit: neither a WCVP life form nor a USDA shape says what it is
- Cardamine breweri var. breweri: no habit: neither a WCVP life form nor a USDA shape says what it is
- Carex filifolia: a second USDA row of the same accepted name
- Carex kobomugi: no mature height in any source
- Castanea pumila: no mature height in any source
- Ceanothus ×flexilis [cuneatus × prostratus]: no mature height in any source
- Ceratophyllum demersum: no mature height in any source
- Cercis canadensis var. texensis: a second USDA row of the same accepted name
- Chaenactis douglasii: no habit: neither a WCVP life form nor a USDA shape says what it is
- Chamerion angustifolium ssp. angustifolium: no habit: neither a WCVP life form nor a USDA shape says what it is
- Chasmanthium sessiliflorum: a second USDA row of the same accepted name
- Cibotium glaucum: no habit: neither a WCVP life form nor a USDA shape says what it is
- Cirsium foliosum: no habit: neither a WCVP life form nor a USDA shape says what it is
- Citrus ×sinensis [maxima × reticulata]: a second USDA row of the same accepted name
- Claytonia sibirica var. sibirica: no habit: neither a WCVP life form nor a USDA shape says what it is
- Cleome isomeris: no mature height in any source
- Colutea arborescens: no mature height in any source
- Conoclinium coelestinum: no habit: neither a WCVP life form nor a USDA shape says what it is
- Cortaderia selloana: no mature height in any source
- Corylus cornuta var. californica: a second USDA row of the same accepted name
- Cotoneaster integerrimus: no mature height in any source
- Cotoneaster salicifolius: no mature height in any source
- Crataegus ×anomala [intricata × mollis]: no mature height in any source
- Crepis acuminata: no habit: neither a WCVP life form nor a USDA shape says what it is
- Crepis modocensis: no habit: neither a WCVP life form nor a USDA shape says what it is
- Crepis occidentalis: no habit: neither a WCVP life form nor a USDA shape says what it is
- Crepis runcinata: no habit: neither a WCVP life form nor a USDA shape says what it is
- Crotalaria juncea: no mature height in any source
- Dasiphora fruticosa ssp. floribunda: no habit: neither a WCVP life form nor a USDA shape says what it is
- Deschampsia beringensis: no mature height in any source
- Desmodium intortum: no mature height in any source
- Deutzia gracilis: no mature height in any source
- Dichanthium annulatum: no mature height in any source
- Digitaria ciliaris: no mature height in any source
- Dracopis amplexicaulis: no habit: neither a WCVP life form nor a USDA shape says what it is
- Elephantopus carolinianus: no habit: neither a WCVP life form nor a USDA shape says what it is
- Elodea canadensis: no mature height in any source
- Elymus trachycaulus: no mature height in any source
- Encelia farinosa: no habit: neither a WCVP life form nor a USDA shape says what it is
- Engelmannia peristenia: no mature height in any source
- Erigeron compositus: no habit: neither a WCVP life form nor a USDA shape says what it is
- Erigeron eatonii: no habit: neither a WCVP life form nor a USDA shape says what it is
- Erigeron filifolius: no habit: neither a WCVP life form nor a USDA shape says what it is
- Erigeron linearis: no habit: neither a WCVP life form nor a USDA shape says what it is
- Erigeron peregrinus: no habit: neither a WCVP life form nor a USDA shape says what it is
- Eriogonum microthecum: no habit: neither a WCVP life form nor a USDA shape says what it is
- Erythrina variegata: no mature height in any source
- Euonymus alatus: no mature height in any source
- Euonymus bungeanus: no mature height in any source
- Euonymus fortunei: no mature height in any source
- Euonymus patens: no mature height in any source
- Eurybia glauca: no habit: neither a WCVP life form nor a USDA shape says what it is
- Eurybia macrophylla: no habit: neither a WCVP life form nor a USDA shape says what it is
- Euthamia occidentalis: no habit: neither a WCVP life form nor a USDA shape says what it is
- Eutrochium fistulosum: no habit: neither a WCVP life form nor a USDA shape says what it is
- Festuca idahoensis ssp. roemeri: no mature height in any source
- Forestiera pubescens var. pubescens: no mature height in any source
- Forsythia ×intermedia [suspensa × viridissima]: no mature height in any source
- Frangula alnus: no mature height in any source
- Frangula betulifolia ssp. betulifolia: no habit: neither a WCVP life form nor a USDA shape says what it is
- Galium oreganum: no habit: neither a WCVP life form nor a USDA shape says what it is
- Ginkgo biloba: no mature height in any source
- Gutierrezia sarothrae: no habit: neither a WCVP life form nor a USDA shape says what it is
- Hedysarum boreale ssp. boreale var. boreale: no habit: neither a WCVP life form nor a USDA shape says what it is
- Helianthella uniflora: no habit: neither a WCVP life form nor a USDA shape says what it is
- Helianthus angustifolius: no habit: neither a WCVP life form nor a USDA shape says what it is
- Helianthus grosseserratus: no habit: neither a WCVP life form nor a USDA shape says what it is
- Helianthus maximiliani: no mature height in any source
- Helianthus nuttallii: no habit: neither a WCVP life form nor a USDA shape says what it is
- Heliopsis helianthoides var. scabra: no mature height in any source
- Hemarthria altissima: no mature height in any source
- Hemerocallis: not a species
- Henriettea squamulosum: no habit: neither a WCVP life form nor a USDA shape says what it is
- Heterotheca villosa var. villosa: no habit: neither a WCVP life form nor a USDA shape says what it is
- Hieracium albiflorum: no habit: neither a WCVP life form nor a USDA shape says what it is
- Hymenoclea monogyra: no habit: neither a WCVP life form nor a USDA shape says what it is
- Iberis sempervirens: no mature height in any source
- Ipomopsis aggregata ssp. aggregata: no habit: neither a WCVP life form nor a USDA shape says what it is
- Jacquemontia ovalifolia ssp. sandwicensis: no habit: neither a WCVP life form nor a USDA shape says what it is
- Juncus mexicanus: a second USDA row of the same accepted name
- Lathyrus latifolius: no mature height in any source
- Lathyrus sylvestris: no mature height in any source
- Lemna minor: no mature height in any source
- Lespedeza bicolor: no mature height in any source
- Lespedeza thunbergii: no mature height in any source
- Leucothoe fontanesiana: no mature height in any source
- Liatris punctata: no habit: neither a WCVP life form nor a USDA shape says what it is
- Liatris squarrulosa: no habit: neither a WCVP life form nor a USDA shape says what it is
- Lotus pedunculatus: no mature height in any source
- Lupinus elegans: no habit: neither a WCVP life form nor a USDA shape says what it is
- Lupinus ×alpestris [argenteus × caudatus]: no habit: neither a WCVP life form nor a USDA shape says what it is
- Malus: not a species
- Malus mandshurica: no mature height in any source
- Malus toringo: a second USDA row of the same accepted name
- Microseris nutans: no habit: neither a WCVP life form nor a USDA shape says what it is
- Monarda fistulosa ssp. fistulosa var. menthifolia: no habit: neither a WCVP life form nor a USDA shape says what it is
- Myosurus apetalus var. borealis: no habit: neither a WCVP life form nor a USDA shape says what it is
- Nuphar lutea ssp. polysepala: no habit: neither a WCVP life form nor a USDA shape says what it is
- Nymphaea mexicana: no mature height in any source
- Oenothera caespitosa: no accepted name in GBIF or WCVP
- Oenothera elata ssp. hookeri: no habit: neither a WCVP life form nor a USDA shape says what it is
- Oligoneuron rigidum var. rigidum: no habit: neither a WCVP life form nor a USDA shape says what it is
- Packera aurea: no habit: neither a WCVP life form nor a USDA shape says what it is
- Packera cana: no habit: neither a WCVP life form nor a USDA shape says what it is
- Packera glabella: no habit: neither a WCVP life form nor a USDA shape says what it is
- Panicum hemitomon: no mature height in any source
- Paspalum hieronymi: no mature height in any source
- Paspalum nicorae: no mature height in any source
- Pectis angustifolia: no habit: neither a WCVP life form nor a USDA shape says what it is
- Penstemon hartwegii: no mature height in any source
- Penstemon heterophyllus ssp. purdyi: no habit: neither a WCVP life form nor a USDA shape says what it is
- Penstemon palmeri: no mature height in any source
- Petasites frigidus var. sagittatus: no habit: neither a WCVP life form nor a USDA shape says what it is
- Phlox maculata ssp. maculata: no habit: neither a WCVP life form nor a USDA shape says what it is
- Picrothamnus desertorum: no habit: neither a WCVP life form nor a USDA shape says what it is
- Pluchea odorata var. odorata: no habit: neither a WCVP life form nor a USDA shape says what it is
- Poa alpina: no mature height in any source
- Poa glauca ssp. glauca: no mature height in any source
- Polygala cowellii: no habit: neither a WCVP life form nor a USDA shape says what it is
- Polygonum hydropiperoides: no mature height in any source
- Populus ×canadensis [deltoides × nigra]: no mature height in any source
- Potamogeton amplifolius: no mature height in any source
- Potamogeton crispus: no mature height in any source
- Potamogeton epihydrus: no mature height in any source
- Potamogeton foliosus ssp. fibrillosus: no mature height in any source
- Potamogeton gramineus: no mature height in any source
- Potamogeton natans: no mature height in any source
- Potamogeton nodosus: no mature height in any source
- Potamogeton praelongus: no mature height in any source
- Potamogeton robbinsii: no mature height in any source
- Potamogeton zosteriformis: no mature height in any source
- Potentilla diversifolia: no habit: neither a WCVP life form nor a USDA shape says what it is
- Prunus fruticosa: no mature height in any source
- Prunus tenella: no mature height in any source
- Pseudoroegneria spicata ssp. inermis: no mature height in any source
- Pyrus calleryana: no mature height in any source
- Pyrus ussuriensis: no mature height in any source
- Quercus acutissima: no mature height in any source
- Ratibida pinnata: no habit: neither a WCVP life form nor a USDA shape says what it is
- Ratibida tagetes: no habit: neither a WCVP life form nor a USDA shape says what it is
- Rhus aromatica var. serotina: no mature height in any source
- Robinia hispida var. fertilis: no mature height in any source
- Rosa wichuraiana: no habit: neither a WCVP life form nor a USDA shape says what it is
- Rubus flagellaris: no mature height in any source
- Rudbeckia maxima: no habit: neither a WCVP life form nor a USDA shape says what it is
- Rudbeckia nitida: no mature height in any source
- Salix alaxensis: no mature height in any source
- Salix bebbiana: no mature height in any source
- Salix hookeriana: no mature height in any source
- Salix lasiolepis: no mature height in any source
- Salix ligulifolia: no mature height in any source
- Salix niphoclada: no mature height in any source
- Salix purpurea: no mature height in any source
- Salix ×cottetii: no mature height in any source
- Salvia azurea var. grandiflora: no mature height in any source
- Sanguisorba minor: no mature height in any source
- Schizachyrium scoparium var. divergens: a second USDA row of the same accepted name
- Senecio hydrophiloides: no habit: neither a WCVP life form nor a USDA shape says what it is
- Senecio integerrimus: no habit: neither a WCVP life form nor a USDA shape says what it is
- Senecio triangularis: no habit: neither a WCVP life form nor a USDA shape says what it is
- Sideroxylon reclinatum ssp. reclinatum: no habit: neither a WCVP life form nor a USDA shape says what it is
- Sloanea berteriana: no habit: neither a WCVP life form nor a USDA shape says what it is
- Solanum lycopersicum var. lycopersicum: no habit: neither a WCVP life form nor a USDA shape says what it is
- Solidago caesia: no habit: neither a WCVP life form nor a USDA shape says what it is
- Solidago fistulosa: no habit: neither a WCVP life form nor a USDA shape says what it is
- Solidago flexicaulis: no habit: neither a WCVP life form nor a USDA shape says what it is
- Solidago uliginosa var. uliginosa: no habit: neither a WCVP life form nor a USDA shape says what it is
- Spiraea japonica: no mature height in any source
- Spiraea prunifolia: no mature height in any source
- Spiraea trilobata: no mature height in any source
- Spirodela polyrrhiza: no mature height in any source
- Stenotus armerioides var. armerioides: no habit: neither a WCVP life form nor a USDA shape says what it is
- Stuckenia filiformis ssp. filiformis: no mature height in any source
- Stuckenia pectinata: no mature height in any source
- Symphyotrichum chilense var. chilense: no accepted name in GBIF or WCVP
- Symphyotrichum lanceolatum ssp. hesperium var. hesperium: no habit: neither a WCVP life form nor a USDA shape says what it is
- Symphyotrichum lanceolatum ssp. lanceolatum var. hirsuticaule: no habit: neither a WCVP life form nor a USDA shape says what it is
- Symphyotrichum lateriflorum var. lateriflorum: no habit: neither a WCVP life form nor a USDA shape says what it is
- Symphyotrichum subspicatum var. subspicatum: no habit: neither a WCVP life form nor a USDA shape says what it is
- Syringa villosa: no mature height in any source
- Taxodium distichum: a second USDA row of the same accepted name
- Taxus ×media [baccata × cuspidata]: no mature height in any source
- Teucrium canadense: no habit: neither a WCVP life form nor a USDA shape says what it is
- Tillandsia usneoides: no mature height in any source
- Trema micrantha: no habit: neither a WCVP life form nor a USDA shape says what it is
- Trifolium vesiculosum: no habit: neither a WCVP life form nor a USDA shape says what it is
- Vaccinium elliottii: a second USDA row of the same accepted name
- Vicia villosa ssp. varia: no mature height in any source
- Vulpia myuros: no mature height in any source
- Wikstroemia uva-ursi: no habit: neither a WCVP life form nor a USDA shape says what it is
- Wyethia amplexicaulis: no habit: neither a WCVP life form nor a USDA shape says what it is
- Wyethia mollis: no habit: neither a WCVP life form nor a USDA shape says what it is
- Zoysia japonica: no mature height in any source
- Zoysia matrella: no mature height in any source
- ×Hesperotropsis leylandii [Hesperocyparis macrocarpa × Callitropsis nootkatensis]: no mature height in any source

</details>
