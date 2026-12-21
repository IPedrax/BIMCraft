# The plant library: what the collector made

Fetched 2026-12-19. Made by `tools/plants/collect.py --build`; do not edit by hand.

## Totals

- USDA plants with characteristics read: 2186
- Entries in the library: 1945
- Left out: 241
- `library.json.gz`: 535,862 bytes (3,535,839 as JSON)

## Entries per habit

| | Entries | Share |
|---|---:|---:|
| grass | 493 | 25.3 % |
| tree_oval | 330 | 17.0 % |
| perennial | 306 | 15.7 % |
| shrub | 272 | 14.0 % |
| shrub_dwarf | 112 | 5.8 % |
| annual | 110 | 5.7 % |
| tree_round | 70 | 3.6 % |
| climber | 53 | 2.7 % |
| tree_spreading | 41 | 2.1 % |
| groundcover | 32 | 1.6 % |
| aquatic | 31 | 1.6 % |
| tree_conical | 31 | 1.6 % |
| bulb | 26 | 1.3 % |
| fern | 20 | 1.0 % |
| palm | 9 | 0.5 % |
| succulent | 6 | 0.3 % |
| tree_columnar | 3 | 0.2 % |

## Entries per region they are native to (TDWG level 1; a plant counts in each of its own)

| | Entries | Share |
|---|---:|---:|
| Northern America | 1531 | 78.7 % |
| Temperate Asia | 439 | 22.6 % |
| Southern America | 307 | 15.8 % |
| Europe | 287 | 14.8 % |
| Tropical Asia | 211 | 10.8 % |
| Africa | 190 | 9.8 % |
| (not known) | 61 | 3.1 % |
| Australasia | 61 | 3.1 % |
| Pacific | 56 | 2.9 % |

## Coverage per field

| Field | Entries with a value | Share |
|---|---:|---:|
| `mature_height` | 1945 | 100.0 % |
| `mature_spread` | 0 | 0.0 % |
| `leaf` | 1945 | 100.0 % |
| `growth_rate` | 1871 | 96.2 % |
| `water_need` | 1797 | 92.4 % |
| `water_mm_week` | 0 | 0.0 % |
| `min_temp_c` | 1939 | 99.7 % |
| `light` | 1898 | 97.6 % |
| `soil` | 1906 | 98.0 % |
| `ph` | 1911 | 98.3 % |
| `foliage_color` | 1930 | 99.2 % |
| `flower_color` | 885 | 45.5 % |
| `bloom` | 1819 | 93.5 % |
| `uses` | 270 | 13.9 % |
| `native` | 1884 | 96.9 % |
| `years_to_mature` | 0 | 0.0 % |

## Common names per language

The languages the app is translated to first, then the twenty with most names.

| Language | Entries with a name | Share |
|---|---:|---:|
| en | 1945 | 100.0 % |
| cs | 585 | 30.1 % |
| de | 647 | 33.3 % |
| es | 230 | 11.8 % |
| fr | 526 | 27.0 % |
| it | 153 | 7.9 % |
| nl | 466 | 24.0 % |
| pl | 555 | 28.5 % |
| pt | 208 | 10.7 % |
| tr | 232 | 11.9 % |
| vi | 210 | 10.8 % |
| zh | 977 | 50.2 % |
| zh-tw | 538 | 27.7 % |
| ar | 686 | 35.3 % |
| ru | 675 | 34.7 % |
| fi | 651 | 33.5 % |
| arz | 645 | 33.2 % |
| zh-cn | 633 | 32.5 % |
| zh-hans | 606 | 31.2 % |
| fa | 594 | 30.5 % |
| sv | 552 | 28.4 % |
| ja | 535 | 27.5 % |
| nb | 513 | 26.4 % |
| nn | 418 | 21.5 % |
| bg | 417 | 21.4 % |
| et | 406 | 20.9 % |
| uk | 361 | 18.6 % |
| hu | 349 | 17.9 % |
| cy | 332 | 17.1 % |
| da | 318 | 16.3 % |
| sl | 317 | 16.3 % |
| lt | 312 | 16.0 % |
| hsb | 309 | 15.9 % |

405 languages in all.

## Conflicts between sources

221 logged; the first source in the order USDA, WCVP, GBIF, Wikidata that gives a field is kept (a family: GBIF, then WCVP, then USDA).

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
- … and 21 more

## Left out, and why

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
