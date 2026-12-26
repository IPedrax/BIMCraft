"""What each family of the library is: its category, by its folder or its own name, and where that category holds products of
many kinds, the one it is (a fixture's `kind`, or the IFC class it goes out as). None is generic: `of` refuses it."""


def ifc(cls, predefined="NOTDEFINED", name=None):
    v = {"class": cls, "predefined": predefined}
    return {"ifc": {**v, "name": name} if name else v}


def appliance(kind):
    return ("specialty", ifc("IFCELECTRICAPPLIANCE", kind))


HEATER, CHIMNEY = ifc("IFCSPACEHEATER"), ifc("IFCCHIMNEY")
FOLDERS = {
    "Appliances": ("specialty", {}), "Bathroom": ("plumbing", {}), "Beams": ("beam", {}), "Bedroom": ("furniture", {}),
    "Decor": ("furniture", {}), "Decorative Columns": ("column", {}), "Faucets": ("plumbing", {}),
    "Heating and Services": ("mechanical", {}), "Kitchen": ("casework", {}), "Ladders": ("specialty", {}),
    "Leisure": ("specialty", {}), "Lighting": ("lighting", {}), "Office": ("furniture", {}), "Outdoor": ("site", {}), "People": ("entourage", {}),
    "Seating": ("furniture", {}), "Storage": ("furniture", {}), "Structural Columns": ("structuralcolumn", {}),
    "Tables": ("furniture", {}), "Vehicles": ("entourage", {}),
    "HVAC": ("mechanical", {}), "HVAC/Air Handling": ("mechanical", ifc("IFCUNITARYEQUIPMENT", "AIRHANDLER")),
    "HVAC/Fan Coils": ("mechanical", ifc("IFCUNITARYEQUIPMENT", "AIRCONDITIONINGUNIT")), "HVAC/Fans": ("mechanical", ifc("IFCFAN")),
    "HVAC/Air Terminals": ("mechanical", ifc("IFCAIRTERMINAL", "DIFFUSER")), "Drainage": ("drain", {"kind": "floor_drain"}),
    "Fire Protection": ("fireprotection", {}), "Renewables": ("mechanical", ifc("IFCSOLARDEVICE", "SOLARPANEL")),
    "Drainage/Roof Drains": ("drain", {"kind": "roof_drain"}), "Bathroom/Shower Trays": ("plumbing", {"kind": "shower"}),
    "Bathroom/Baths": ("plumbing", {"kind": "bath"}), "Bathroom/Showers": ("plumbing", {"kind": "shower"}),
}
FAMILIES = {
    "Induction Hob": appliance("ELECTRICCOOKER"), "Gas Hob": ("specialty", ifc("IFCBURNER")), "Built-In Oven": appliance("ELECTRICCOOKER"), "Range Cooker": appliance("ELECTRICCOOKER"),
    "Fridge Freezer": appliance("FRIDGE_FREEZER"), "Under-Counter Fridge": appliance("REFRIGERATOR"),
    "Dishwasher": appliance("DISHWASHER"), "Washing Machine": appliance("WASHINGMACHINE"), "Tumble Dryer": appliance("TUMBLEDRYER"),
    "Microwave Oven": appliance("MICROWAVE"),
    "Close-Coupled Toilet": ("plumbing", {"kind": "wc"}), "Wall-Hung Toilet": ("plumbing", {"kind": "wc"}),
    "Bidet": ("plumbing", {"kind": "bidet"}), "Urinal": ("plumbing", {"kind": "urinal"}),
    **{n: ("plumbing", {"kind": "lav"}) for n in ("Pedestal Basin", "Vanity Unit", "Cloakroom Basin", "Trough Basin", "Oval Wall Basin", "Rectangular Wall Basin",
                                            "Double Vanity Unit", "Double Oval Wall Basin", "Double Rectangular Wall Basin")},
    **{n: ("specialty", {}) for n in ("Toilet Cubicles", "Round Mirror", "Mirror Cabinet", "Grab Rail", "Towel and Paper Set", "Locker Bank", "Whiteboard", "Aquarium")},
    "Hand Dryer": appliance("HANDDRYER"), "Copier": ("specialty", {}),
    "Towel Radiator": ("mechanical", ifc("IFCSPACEHEATER", "RADIATOR")), "Panel Radiator": ("mechanical", ifc("IFCSPACEHEATER", "RADIATOR")),
    "Column Radiator": ("mechanical", ifc("IFCSPACEHEATER", "RADIATOR")), "Wall Boiler": ("mechanical", ifc("IFCBOILER", "WATER")),
    "Hot Water Cylinder": ("mechanical", ifc("IFCTANK", "STORAGE")),
    "Wall Air Conditioner": ("mechanical", ifc("IFCUNITARYEQUIPMENT", "SPLITSYSTEM")),
    "Heat Pump Outdoor Unit": ("mechanical", ifc("IFCUNITARYEQUIPMENT", "SPLITSYSTEM")),
    "Twin-Fan Heat Pump": ("mechanical", ifc("IFCUNITARYEQUIPMENT", "SPLITSYSTEM")),
    "Warm Air Furnace": ("mechanical", ifc("IFCUNITARYEQUIPMENT", "AIRHANDLER")),
    **{n: ("mechanical", HEATER) for n in ("Wood Stove", "Classic Fireplace", "Suspended Fireplace")},
    **{n: ("mechanical", CHIMNEY) for n in ("Masonry Chimney", "Two-Flue Masonry Chimney", "Three-Flue Masonry Chimney", "Steel Chimney")},
    "Fire Extinguisher": ("fireprotection", {}), "Smoke Detector": ("firealarm", ifc("IFCSENSOR", "SMOKESENSOR")),
    "Potted Leaf Plant": ("planting", {}), "Indoor Tree": ("planting", {}),
    "Rooftop Unit": ("mechanical", ifc("IFCUNITARYEQUIPMENT", "ROOFTOPUNIT")),
    **{n: ("mechanical", ifc("IFCAIRTOAIRHEATRECOVERY")) for n in ("Ceiling Heat Recovery Unit", "Wall Heat Recovery Unit")},
    **{n: ("mechanical", ifc("IFCFAN", "CENTRIFUGALBACKWARDINCLINEDCURVED")) for n in ("Upblast Roof Fan", "Downblast Roof Fan")},
    "Centrifugal Utility Fan": ("mechanical", ifc("IFCFAN", "CENTRIFUGALFORWARDCURVED")),
    "Roof Cowl": ("mechanical", ifc("IFCAIRTERMINAL", "LOUVRE")), "Disc Exhaust Valve": ("mechanical", ifc("IFCAIRTERMINAL", "REGISTER")),
    **{n: ("mechanical", ifc("IFCAIRTERMINAL", "GRILLE")) for n in ("Return Air Grille", "Wall Air Grille")},
    "Variable Air Volume Box": ("mechanical", ifc("IFCAIRTERMINALBOX", "VARIABLEFLOWPRESSUREINDEPENDANT")),
    "Air-Cooled Chiller": ("mechanical", ifc("IFCCHILLER", "AIRCOOLED")), "Water-Cooled Chiller": ("mechanical", ifc("IFCCHILLER", "WATERCOOLED")),
    "Cooling Tower": ("mechanical", ifc("IFCCOOLINGTOWER", "MECHANICALINDUCEDDRAFT")), "Dry Cooler": ("mechanical", ifc("IFCCONDENSER", "AIRCOOLED")),
    "Refrigerant Outdoor Unit": ("mechanical", ifc("IFCUNITARYEQUIPMENT", "SPLITSYSTEM")),
    "Floor-Standing Boiler": ("mechanical", ifc("IFCBOILER", "WATER")), "Electric Water Heater": ("mechanical", ifc("IFCTANK", "STORAGE")),
    "Inline Pump": ("mechanical", ifc("IFCPUMP", "VERTICALINLINE")), "End-Suction Pump": ("mechanical", ifc("IFCPUMP", "ENDSUCTION")),
    "Booster Pump Set": ("mechanical", ifc("IFCPUMP")), "Expansion Vessel": ("mechanical", ifc("IFCTANK", "EXPANSION")),
    "Buffer Tank": ("mechanical", ifc("IFCTANK", "STORAGE")), "Plate Heat Exchanger": ("mechanical", ifc("IFCHEATEXCHANGER", "PLATE")),
    "Unit Heater": ("mechanical", ifc("IFCSPACEHEATER", "CONVECTOR")), "Air Curtain": ("mechanical", ifc("IFCUNITARYEQUIPMENT")),
    **{n: ("fireprotection", ifc("IFCFIRESUPPRESSIONTERMINAL", "SPRINKLER")) for n in ("Pendent Sprinkler", "Upright Sprinkler", "Sidewall Sprinkler")},
    "Hose Reel Cabinet": ("fireprotection", ifc("IFCFIRESUPPRESSIONTERMINAL", "HOSEREEL")),
    "Pillar Hydrant": ("fireprotection", ifc("IFCFIRESUPPRESSIONTERMINAL", "FIREHYDRANT")),
    **{n: ("mechanical", ifc("IFCSOLARDEVICE", "SOLARCOLLECTOR")) for n in ("Flat-Plate Solar Collector", "Evacuated Tube Solar Collector", "Thermosiphon Solar Water Heater")},
    "Solar Inverter": ("equipment", ifc("IFCTRANSFORMER", "INVERTER")), "Home Battery": ("equipment", ifc("IFCELECTRICFLOWSTORAGEDEVICE", "BATTERY")),
    **{n: ("mechanical", ifc("IFCELECTRICGENERATOR", "STANDALONE")) for n in ("Small Wind Turbine", "Vertical-Axis Wind Turbine")},
    "Upright Piano": ("furniture", {}), "Grand Piano": ("furniture", {}),
    "Wall Television": ("audiovisual", ifc("IFCAUDIOVISUALAPPLIANCE", "DISPLAY")),
    "Hi-Fi Set": ("audiovisual", ifc("IFCAUDIOVISUALAPPLIANCE", "PLAYER")),
    "Bicycle": ("entourage", {}), "Street Lamp": ("lighting", {}), "Lit Bollard": ("lighting", {}),
}


def of(folder, name, said):
    """The category of family `name` in `folder` and what else says so; a door's, a window's or an opening's says its own."""
    if said in ("door", "window"):
        return said, {}
    category, more = FAMILIES.get(name) or FOLDERS.get(folder) or FOLDERS[folder.split("/")[0]]
    assert category != "generic", name
    return category, more
