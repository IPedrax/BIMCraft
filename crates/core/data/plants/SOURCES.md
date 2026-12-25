# The plant library's sources

`library.json.gz` was made by `tools/plants/collect.py` from what it fetched by 2026-12-24. It holds 4739 plants. Every value of an entry names its source in the entry's `sources`; this file says what each source is, what its licence says and where that was read. It is written by the collector: change the collector, not this file.

## USDA PLANTS, the characteristics of its plants (`usda`)

- **In the library as:** USDA, NRCS. The PLANTS Database (plants.usda.gov, 2026-12-19), National Plant Data Team, Greensboro, NC, USA. Plant information not copyrighted.
- **Fetched from:** https://plantsservices.sc.egov.usda.gov/api/ (the service behind plants.usda.gov)
- **Its licence, as read:** USDA's PLANTS Help Document says the plant information (distribution maps, lists and text) is not copyrighted, and its Citations and Acknowledgements sheet asks for the citation: USDA, NRCS. (year). The PLANTS Database (http://plants.usda.gov, date). National Plant Data Team, Greensboro, NC 27401-4901 USA. Read through a search of plants.usda.gov/assets/docs/ (PLANTS_Help_Document.pdf, CitationsandAcknowledgements.pdf), the site itself being drawn by script: read the two documents again before a release.
- **What was taken:** 2186 plants with characteristics read, on 2026-12-19. Its service has not answered every time since, so what it gave is kept in tools/plants/usda.json.gz and read from there.
- **Values in the library from it:**

  | Field | Entries |
  |---|---:|
  | leaf | 1936 |
  | mature_height | 1936 |
  | habit | 1935 |
  | common names | 1934 |
  | hardiness_zone | 1930 |
  | min_temp_c | 1930 |
  | foliage_color | 1922 |
  | ph | 1902 |
  | soil | 1898 |
  | light | 1889 |
  | growth_rate | 1862 |
  | bloom | 1811 |
  | water_need | 1790 |
  | flower_color | 881 |

## The World Checklist of Vascular Plants (Royal Botanic Gardens, Kew) (`wcvp`)

- **In the library as:** WCVP: The World Checklist of Vascular Plants, version 16 (extracted 04/06/2026), Royal Botanic Gardens, Kew. CC BY 3.0.
- **Fetched from:** https://sftp.kew.org/pub/data-repositories/WCVP/wcvp.zip
- **Its licence, as read:** The archive's own README_WCVP.xlsx says: Licensed under http://creativecommons.org/licenses/by/3.0; Version 16; Extracted: 04/06/2026.
- **What was taken:** life form, and where each plant is native by TDWG region.
- **Values in the library from it:**

  | Field | Entries |
  |---|---:|
  | native | 4676 |
  | native_regions | 4676 |
  | habit | 4568 |
  | botanical | 25 |
  | family | 25 |

## GBIF Backbone Taxonomy, and counts of living specimen records (`gbif`)

- **In the library as:** GBIF Secretariat. GBIF Backbone Taxonomy, https://doi.org/10.15468/39omei, and counts of living specimen records, through GBIF.org. CC BY 4.0.
- **Fetched from:** https://api.gbif.org/v1/ (species/match, occurrence/count)
- **Its licence, as read:** The dataset's own record (api.gbif.org/v1/dataset/d7dddbf4-2cf0-4f39-9b2a-bb099caae36c) gives its licence as http://creativecommons.org/licenses/by/4.0/legalcode and its citation as: GBIF Secretariat (2023). GBIF Backbone Taxonomy. Checklist dataset https://doi.org/10.15468/39omei accessed via GBIF.org. A count of records is a number from GBIF's index: no record's content is taken.
- **What was taken:** each name matched to its accepted one (of the world's plants, by the backbone's own file, hosted-datasets.gbif.org/datasets/backbone/current/simple.txt.gz); the count of LIVING_SPECIMEN records of each species.
- **Values in the library from it:**

  | Field | Entries |
  |---|---:|
  | popularity | 4739 |
  | botanical | 4714 |
  | family | 4714 |
  | habit | 1 |

## Wikidata (`wikidata`)

- **In the library as:** Wikidata (wikidata.org). CC0 1.0.
- **Fetched from:** https://query.wikidata.org/sparql and https://www.wikidata.org/w/api.php
- **Its licence, as read:** Wikidata:Licensing says: "All structured data (i.e. the main, Property, Lexeme, and EntitySchema namespaces) is released into the public domain under Creative Commons Zero." No text of Wikipedia is taken.
- **What was taken:** common names in every language it has them in, uses, the POWO id and how many sites link each item.
- **Values in the library from it:**

  | Field | Entries |
  |---|---:|
  | common names | 87300 |
  | popularity | 4739 |
  | uses | 886 |

## AusTraits, the traits of Australia's plants, native and naturalised (`austraits`)

- **In the library as:** AusTraits: a curated plant trait database for the Australian flora, version 8.0.0, https://doi.org/10.5281/zenodo.3568417. AusTraits contributors. CC BY 4.0.
- **Fetched from:** https://doi.org/10.5281/zenodo.24543275 (austraits-8.0.0.zip)
- **Its licence, as read:** Its metadata.yml says: rights: CC-BY-4.0, rights_holder: AusTraits contributors, https://creativecommons.org/licenses/by/4.0/. Zenodo's record says the same.
- **What was taken:** what floras say of a species' height (`plant_height`, for a climber `plant_height_climbing_plant`: rows of a species, from literature or from a flora's specimens), its leaves' phenology, and its growth form where WCVP has no life form. Not used: heights of single plants and stands (the herbarium vouchers' notes among them), and the data set Wenk_2025, whose heights and widths were read from floras in part by a language model, as its methods say.
- **Values in the library from it:**

  | Field | Entries |
  |---|---:|
  | mature_height | 1085 |
  | leaf | 322 |
  | habit | 85 |

## UkrTrait, the Ukrainian Plant Trait Database (`ukrtrait`)

- **In the library as:** Vynokurov et al. (2024) Ukrainian Plant Trait Database: UkrTrait v. 1.0, https://doi.org/10.5281/zenodo.10607076. CC BY 4.0.
- **Fetched from:** https://doi.org/10.5281/zenodo.10607076 (database-literature-traits.csv)
- **Its licence, as read:** Zenodo's record gives its licence as Creative Commons Attribution 4.0 International.
- **What was taken:** `plantHeight_dobr`, "Average height of a whole plant (source: Dobrochaeva 1987)", of wild and cultivated plants of Ukraine; the months they flower in; leaf phenology; growth form where WCVP has none.
- **Values in the library from it:**

  | Field | Entries |
  |---|---:|
  | bloom | 1522 |
  | mature_height | 1504 |
  | leaf | 401 |
  | habit | 6 |

## BROT 2.0, plants of the Mediterranean Basin (`brot`)

- **In the library as:** Tavsanoglu and Pausas (2018) BROT 2.0, a functional trait database for Mediterranean Basin plants, https://doi.org/10.6084/m9.figshare.5280868. CC0 1.0.
- **Fetched from:** https://doi.org/10.6084/m9.figshare.5280868 (BROT2_dat.csv)
- **Its licence, as read:** Figshare's record gives its licence as CC0.
- **What was taken:** `Height`, where its method is a general reference or a compilation (floras), not a measure of single plants.
- **Values in the library from it:**

  | Field | Entries |
  |---|---:|
  | mature_height | 54 |

## Dantas and Pausas, traits of tropical woody plants of Africa and the Americas (`dantas`)

- **In the library as:** Dantas and Pausas (2020) Data from: Megafauna biogeography explains plant functional trait variation in the tropics, https://doi.org/10.5061/dryad.3xsj3txc0. CC0 1.0.
- **Fetched from:** https://doi.org/10.5061/dryad.3xsj3txc0 (final_dataset.csv, by Zenodo's copy, record 4968442)
- **Its licence, as read:** Dryad's data are under CC0 1.0, as Zenodo's record of it says.
- **What was taken:** `hmax`, the maximum height the floras it names give.
- **Values in the library from it:**

  | Field | Entries |
  |---|---:|
  | mature_height | 61 |

## PalmTraits 1.0, the world's palms (`palmtraits`)

- **In the library as:** Kissling et al. (2019) PalmTraits 1.0, https://doi.org/10.5061/dryad.ts45225. CC0 1.0.
- **Fetched from:** https://doi.org/10.5061/dryad.ts45225 (PalmTraits_1.0.txt, by Zenodo's copy, record 4979621)
- **Its licence, as read:** Dryad's record gives its licence as CC0 1.0.
- **What was taken:** `MaxStemHeight_m`: the tallest stem recorded, **without the crown on it**, of palms that stand erect on a stem at least as tall as a leaf is long.
- **Values in the library from it:**

  | Field | Entries |
  |---|---:|
  | mature_height | 33 |

## Tallo, trees measured worldwide (`tallo`)

- **In the library as:** Jucker et al. (2022) Tallo database, version 1.0.0, https://doi.org/10.5281/zenodo.6637599. CC BY 4.0.
- **Fetched from:** https://doi.org/10.5281/zenodo.6637599 (Tallo.csv)
- **Its licence, as read:** Zenodo's record gives its licence as Creative Commons Attribution 4.0 International, and asks that Jucker et al. (2022), https://doi.org/10.1111/gcb.16302, be cited too.
- **What was taken:** heights and crown radii of single trees, those it flags as outliers left out. **Most stood in forests, where a crown is narrower than a garden tree's**: at the same height, the middle species measured in both is about two thirds as wide as in Berlin's streets and parks and half as wide as in the Urban Tree Database, so it is asked last.
- **Values in the library from it:**

  | Field | Entries |
  |---|---:|
  | mature_spread | 97 |
  | mature_height | 53 |

## Berlin's tree register (Baumbestand Berlin): street and park trees (`berlin`)

- **In the library as:** Baumbestand Berlin, Geoportal Berlin. Datenlizenz Deutschland Zero 2.0.
- **Fetched from:** https://gdi.berlin.de/services/wfs/baumbestand (WFS)
- **Its licence, as read:** The service's own capabilities say: Für die Nutzung der Daten ist die Datenlizenz Deutschland - Zero - Version 2.0 anzuwenden (https://www.govdata.de/dl-de/zero-2-0): any use, with no condition.
- **What was taken:** height, crown diameter and years since planting of single trees, cultivars left out.
- **Values in the library from it:**

  | Field | Entries |
  |---|---:|
  | mature_spread | 74 |
  | years_to_mature | 23 |
  | mature_height | 7 |

## The Urban Tree Database (USDA Forest Service) (`utd`)

- **In the library as:** McPherson, van Doorn and Peper (2016) Urban tree database, USDA Forest Service, https://doi.org/10.2737/RDS-2016-0005. A work of the United States government, CC0 1.0.
- **Fetched from:** https://doi.org/10.2737/RDS-2016-0005 (Data/TS3_Raw_tree_data.csv). The Forest Service's archive refuses programs, so the file is read from the Internet Archive's copy of it
- **Its licence, as read:** Its metadata says: These data were collected using funding from the U.S. Government and can be used without additional permissions or fees; and asks for its citation. The Department of Agriculture's catalogue (agdatacommons.nal.usda.gov, 27006565) gives its licence as CC0.
- **What was taken:** height, crown diameter and age of street and park trees of 17 cities of the United States.
- **Values in the library from it:**

  | Field | Entries |
  |---|---:|
  | mature_spread | 47 |
  | years_to_mature | 4 |

## USDA Plant Hardiness Zones

A zone is worked out from the coldest a plant bears, by the zones' definition: USDA Plant Hardiness Zone Map, 2012: each zone 10 °F of average annual extreme minimum temperature (zone 1 from -60 °F, each 10 °F wide). The definition is the United States Department of Agriculture's, a federal work.

## How the heights, spreads and years are derived

- **Mature height, from floras** (`austraits`, `brot`, `dantas`): the middle flora's tallest, and its least where floras give one; where none does, the least of their tallest. Nothing where their tallest are more than 5 times apart. `ukrtrait` and `palmtraits` give one number, kept as both ends (`ukrtrait`'s is an average height, not the tallest).
- **A tree's crown** is USDA's shape of it. No other source read says one, so for every tree with no shape from USDA it is **a default BIMCraft chose, no source's value**, and the entry's `sources` say `default` beside the source that says it is a tree: `tree_conical` for the conifers' families (Araucariaceae, Cupressaceae, Pinaceae, Podocarpaceae, Sciadopityaceae, Taxaceae), `tree_round` for the rest, and `tree_spreading` for Cedrus libani, `tree_columnar` for Cupressus sempervirens, `tree_spreading` for Pinus pinea.
- **Kew IDs of USDA's plants** are of the entry's accepted name wherever WCVP accepts it; where a name is two plants', of the one a table in the collector says, with why. Those put right are in tools/plants/REPORT.md.
- **USDA's values are of the entry's own species.** GBIF puts some of USDA's names under an accepted name that WCVP keeps for another species; such an entry has nothing of USDA's, and what the other sources say of its own species, or none, its height too. A name that is a synonym or a variety of the same species keeps USDA's values. Each is in tools/plants/REPORT.md.
- **Which plant a source means**: names come without their authors, so a name WCVP has for two plants (a synonym, unplaced, illegitimate, invalid or misapplied one of each) stands for neither, and nothing is taken by it unless one of them is its accepted name.
- **Mature height, from measured trees** (`tallo`, `berlin`): the 90th to 98th percentile of a species' trees, 50 at least (in Berlin, 50 of them 40 years old or more). Trees of every age are measured, so the middle tree is about half grown; against the mature heights USDA gives the same species, it is the percentiles about the 95th that agree (the table in tools/plants/REPORT.md).
- **Mature spread** (`utd`, `berlin`, `tallo`, the first that can tell): the crown diameters of the species' trees as tall as it is grown (within 25 % of the middle of its mature height), 20 trees at least: from the lower quartile to the upper. A plant whose measured trees are all smaller or taller than its mature height has none. Trees, palms and shrubs only: no open source read gives the spread of other plants.
- **Years to maturity** (`berlin`, then `utd`): trees in classes of 10 years since planting, 20 trees at least in each; the middle age of the first class whose middle tree has reached 90 % of the plant's mature height, where the next class bears it out and a younger class had not. A plant whose trees did not reach it has none.

## What is BIMCraft's own

The words the sources use are turned into the library's (a habit, a colour to draw in, the months of a bloom period, the light a plant bears) by tables in `tools/plants/collect.py`, each with a comment saying what it rests on. They are this project's reading of the sources' words, and `tools/plants/REPORT.md` counts what came of them.

## Read, and not used

Each looked at for heights, spreads or ages when this library was made, and why nothing of it is here:

- **GIFT, the Global Inventory of Floras and Traits** (https://gift.uni-goettingen.de): no licence is given for its data; its authors say it stems from resources with various terms of use. It has heights of 70,000 species: worth asking for.
- **Díaz et al. (2022), the global spectrum of plant form and function** (https://doi.org/10.17871/TRY.81): CC BY, but the TRY File Archive asks for a registration to download; and its height is the mean of all records of a species, which is no mature height of a tree.
- **Ecological Traits of New Zealand Flora** (https://datastore.landcareresearch.co.nz/dataset/ecological-traits-of-new-zealand-flora): CC BY-NC: no commercial use.
- **PLANTATT** (https://www.brc.ac.uk/biblio/plantatt-attributes-british-and-irish-plants-spreadsheet): its page gives no open licence.
- **LEDA** (https://uol.de/en/landeco/research/leda/data-files): its page gives no licence.
- **Pladias** (https://www.pladias.cz/en/homepage/rules): its rules make commercial use subject to approval.
- **e-Flora of South Africa** (https://ipt.sanbi.org.za/resource?r=flora_descriptions): its server refuses programs, and the archived copy found is cut short.
- **Flora descriptions of Plants of the World Online, and World Flora Online** (https://powo.science.kew.org, https://www.worldfloraonline.org): both refuse programs.
- **AusTraits' plant widths** (https://doi.org/10.5281/zenodo.24543275): nearly all are of the data set Wenk_2025, read from floras in part by a language model.
- **Buenos Aires' trees (Arbolado)** (https://data.buenosaires.gob.ar): CC BY 2.5 AR: heights without ages or crowns, so nothing says which trees have grown.
- **FloraVeg.EU** (https://floraveg.eu/download/): its downloads hold no heights.

## Never used

The Royal Horticultural Society, Missouri Botanical Garden's Plant Finder, Plants For A Future, Dave's Garden, nurseries' catalogues, Wikipedia's text, and anything behind a login: none was read.
