# The plant library's sources

`library.json.gz` was made by `tools/plants/collect.py` from what it fetched on 2026-12-19. It holds 1945 plants. Every value of an entry names its source in the entry's `sources`; this file says what each source is, what its licence says and where that was read. It is written by the collector: change the collector, not this file.

## USDA PLANTS, the characteristics of its plants (`usda`)

- **In the library as:** USDA, NRCS. The PLANTS Database (plants.usda.gov), National Plant Data Team, Greensboro, NC, USA. Plant information not copyrighted.
- **Fetched from:** https://plantsservices.sc.egov.usda.gov/api/ (the service behind plants.usda.gov)
- **Its licence, as read:** USDA's PLANTS Help Document says the plant information (distribution maps, lists and text) is not copyrighted, and its Citations and Acknowledgements sheet asks for the citation: USDA, NRCS. (year). The PLANTS Database (http://plants.usda.gov, date). National Plant Data Team, Greensboro, NC 27401-4901 USA. Read through a search of plants.usda.gov/assets/docs/ (PLANTS_Help_Document.pdf, CitationsandAcknowledgements.pdf), the site itself being drawn by script: read the two documents again before a release.
- **What was taken:** 2186 plants with characteristics read.
- **Values in the library from it:**

  | Field | Entries |
  |---|---:|
  | habit | 1945 |
  | leaf | 1945 |
  | mature_height | 1945 |
  | common names | 1943 |
  | hardiness_zone | 1939 |
  | min_temp_c | 1939 |
  | foliage_color | 1930 |
  | ph | 1911 |
  | soil | 1906 |
  | light | 1898 |
  | growth_rate | 1871 |
  | bloom | 1819 |
  | water_need | 1797 |
  | flower_color | 885 |

## The World Checklist of Vascular Plants (Royal Botanic Gardens, Kew) (`wcvp`)

- **In the library as:** WCVP: The World Checklist of Vascular Plants, version 16 (extracted 04/06/2026), Royal Botanic Gardens, Kew. CC BY 3.0.
- **Fetched from:** https://sftp.kew.org/pub/data-repositories/WCVP/wcvp.zip
- **Its licence, as read:** The archive's own README_WCVP.xlsx says: Licensed under http://creativecommons.org/licenses/by/3.0; Version 16; Extracted: 04/06/2026.
- **What was taken:** life form, and where each plant is native by TDWG region.
- **Values in the library from it:**

  | Field | Entries |
  |---|---:|
  | native | 1884 |
  | native_regions | 1884 |
  | habit | 1863 |
  | botanical | 25 |
  | family | 25 |

## GBIF Backbone Taxonomy, and counts of living specimen records (`gbif`)

- **In the library as:** GBIF Secretariat. GBIF Backbone Taxonomy, https://doi.org/10.15468/39omei, and counts of living specimen records, through GBIF.org. CC BY 4.0.
- **Fetched from:** https://api.gbif.org/v1/ (species/match, occurrence/count)
- **Its licence, as read:** The dataset's own record (api.gbif.org/v1/dataset/d7dddbf4-2cf0-4f39-9b2a-bb099caae36c) gives its licence as http://creativecommons.org/licenses/by/4.0/legalcode and its citation as: GBIF Secretariat (2023). GBIF Backbone Taxonomy. Checklist dataset https://doi.org/10.15468/39omei accessed via GBIF.org. A count of records is a number from GBIF's index: no record's content is taken.
- **What was taken:** each name matched to its accepted one; the count of LIVING_SPECIMEN records of each.
- **Values in the library from it:**

  | Field | Entries |
  |---|---:|
  | popularity | 1945 |
  | botanical | 1920 |
  | family | 1920 |

## Wikidata (`wikidata`)

- **In the library as:** Wikidata (wikidata.org). CC0 1.0.
- **Fetched from:** https://query.wikidata.org/sparql and https://www.wikidata.org/w/api.php
- **Its licence, as read:** Wikidata:Licensing says: "All structured data (i.e. the main, Property, Lexeme, and EntitySchema namespaces) is released into the public domain under Creative Commons Zero." No text of Wikipedia is taken.
- **What was taken:** common names in every language it has them in, uses, the POWO id and how many sites link each item.
- **Values in the library from it:**

  | Field | Entries |
  |---|---:|
  | common names | 27138 |
  | popularity | 1945 |
  | uses | 270 |

## USDA Plant Hardiness Zones

A zone is worked out from the coldest a plant bears, by the zones' definition: USDA Plant Hardiness Zone Map, 2012: each zone 10 °F of average annual extreme minimum temperature (zone 1 from -60 °F, each 10 °F wide). The definition is the United States Department of Agriculture's, a federal work.

## What is BIMCraft's own

The words the sources use are turned into the library's (a habit, a colour to draw in, the months of a bloom period, the light a plant bears) by tables in `tools/plants/collect.py`, each with a comment saying what it rests on. They are this project's reading of the sources' words, and `tools/plants/REPORT.md` counts what came of them.

## Not used

The Royal Horticultural Society, Missouri Botanical Garden's Plant Finder, Plants For A Future, Dave's Garden, nurseries' catalogues, Wikipedia's text, and anything behind a login: none was read.
