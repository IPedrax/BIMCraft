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
}
FAMILIES = {
    "Hob": appliance("ELECTRICCOOKER"), "Built-In Oven": appliance("ELECTRICCOOKER"), "Range Cooker": appliance("ELECTRICCOOKER"),
    "Fridge Freezer": appliance("FRIDGE_FREEZER"), "Under-Counter Fridge": appliance("REFRIGERATOR"),
    "Dishwasher": appliance("DISHWASHER"), "Washing Machine": appliance("WASHINGMACHINE"), "Tumble Dryer": appliance("TUMBLEDRYER"),
    "Microwave Oven": appliance("MICROWAVE"),
    "Close-Coupled Toilet": ("plumbing", {"kind": "wc"}), "Wall-Hung Toilet": ("plumbing", {"kind": "wc"}),
    "Bidet": ("plumbing", {"kind": "bidet"}), "Urinal": ("plumbing", {"kind": "urinal"}),
    **{n: ("plumbing", {"kind": "lav"}) for n in ("Pedestal Basin", "Vanity Unit", "Cloakroom Basin", "Trough Basin", "Oval Wall Basin", "Rectangular Wall Basin")},
    "Freestanding Bath": ("plumbing", {"kind": "bath"}), "Built-In Bath": ("plumbing", {"kind": "bath"}),
    "Corner Shower": ("plumbing", {"kind": "shower"}), "Walk-In Shower": ("plumbing", {"kind": "shower"}),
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
    "Masonry Chimney": ("mechanical", CHIMNEY), "Steel Chimney": ("mechanical", CHIMNEY),
    "Fire Extinguisher": ("fireprotection", {}), "Smoke Detector": ("firealarm", ifc("IFCSENSOR", "SMOKESENSOR")),
    "Potted Leaf Plant": ("planting", {}), "Indoor Tree": ("planting", {}),
    "Upright Piano": ("furniture", {}), "Grand Piano": ("furniture", {}),
    "Wall Television": ("audiovisual", ifc("IFCAUDIOVISUALAPPLIANCE", "DISPLAY")),
    "Hi-Fi Set": ("audiovisual", ifc("IFCAUDIOVISUALAPPLIANCE", "PLAYER")),
    "Bicycle": ("entourage", {}), "Street Lamp": ("lighting", {}),
}


def of(folder, name, said):
    """The category of family `name` in `folder` and what else says so; a door's, a window's or an opening's says its own."""
    if said in ("door", "window"):
        return said, {}
    category, more = FAMILIES.get(name) or FOLDERS[folder.split("/")[0]]
    assert category != "generic", name
    return category, more
