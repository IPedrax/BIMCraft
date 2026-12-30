"""Where the library's families join a service: the connectors of each, by the family's name or given with its definition, and
the short ends of pipe and duct drawn at them.

A place is three numbers or formulas over the family's parameters; the way it faces is `+x`, `-y`, `+z` …. Every connector
sits on the family: a pipe's or a duct's has a stub that ends there, `back` long into the body behind it."""
import re

FACING = {"+x": (1, 0, 0), "-x": (-1, 0, 0), "+y": (0, 1, 0), "-y": (0, -1, 0), "+z": (0, 0, 1), "-z": (0, 0, -1)}


def pipe(name, domain, flow, at, to, size, back=40):
    c = {"kind": "pipe", "name": name, "domain": domain, "flow": flow, "at": list(at), "direction": list(FACING[to]), "size": size}
    return c, {"back": back, "to": to}


def cold(at, to="+y", size=15, back=40, name="Cold water"):
    return pipe(name, "cold", "in", at, to, size, back)


def hot(at, to="+y", size=15, back=40, name="Hot water"):
    return pipe(name, "hot", "in", at, to, size, back)


def waste(at, to="+y", size=40, back=40, name="Waste"):
    return pipe(name, "waste", "out", at, to, size, back)


def heating(at, to, size=15, back=40, name="", source=False, water="Heating"):
    """The flow and return of what is heated or cooled by water: `at` and `to` each a pair, or one `to` for both. A `source`
    (a boiler, a chiller) sends the flow out; what it serves takes it in."""
    to = (to, to) if isinstance(to, str) else to
    out, back_in = ("out", "in") if source else ("in", "out")
    return [pipe(f"{water} supply{name}", "hydronic_supply", out, at[0], to[0], size, back),
            pipe(f"{water} return{name}", "hydronic_return", back_in, at[1], to[1], size, back)]


def refrigerant(liquid, gas, to, sizes=(10, 16), back=40):
    return [pipe("Refrigerant liquid", "refrigerant", "both", liquid, to, sizes[0], back),
            pipe("Refrigerant gas", "refrigerant", "both", gas, to, sizes[1], back)]


def duct(name, domain, flow, at, to, size=None, w=None, d=None, back=60):
    """Round by `size`, or rectangular by `w` across and `d` up (`w` along x where it faces up or down)."""
    c = {"kind": "duct", "name": name, "domain": domain, "flow": flow, "at": list(at), "direction": list(FACING[to])}
    c |= {"size": size} if size else {"shape": "rect", "width": w, "depth": d}
    return c, {"back": back, "to": to}


def power(at, to="+y", load=100, volts=230, poles=1, use="equipment", factor=0.95):
    """What it draws, by its `Voltage` and `Load` (VA) parameters, which it gets with these values unless it has its own."""
    c = {"kind": "power", "name": "Power", "system": "power-balanced", "poles": poles, "voltage": "Voltage", "load_va": "Load",
         "power_factor": factor, "classification": use, "at": list(at), "direction": list(FACING[to])}
    return c, {"Voltage": volts, "Load": load}


def data(at, to="+y", name="Data"):
    return {"kind": "data", "name": name, "at": list(at), "direction": list(FACING[to])}, {}


def conduit(name, at, to, size=25, back=40, domain="power", flow="both"):
    """Where cables run out of what makes or stores power."""
    c = {"kind": "conduit", "name": name, "domain": domain, "flow": flow, "at": list(at), "direction": list(FACING[to]), "size": size}
    return c, {"back": back, "to": to}


def earth(at, to="-z"):
    return {"kind": "earthing", "name": "Earth", "at": list(at), "direction": list(FACING[to])}, {}


def flat(joins):
    return [k for j in joins for k in (flat(j) if isinstance(j, list) else [j])]


def of(name, given):
    return flat([*JOINS.get(name, ()), *given])


def electrical(joins):
    return {k: more[k] for c, more in joins if c["kind"] == "power" for k in ("Voltage", "Load")}


def choices(e):
    """`if(a, b, c)` as Rhai writes it, however deep its brackets go."""
    at = re.search(r"(?<!\w)if\(", e)
    if not at:
        return e
    parts, deep, start = [], 0, at.end()
    for i in range(at.end(), len(e)):
        if e[i] == "(":
            deep += 1
        elif e[i] in ",)" and not deep:
            parts.append(choices(e[start:i].strip()))
            start = i + 1
            if e[i] == ")":
                a, b, c = parts
                return f"{e[:at.start()]}(if {a} {{ {b} }} else {{ {c} }}){choices(e[start:])}"
        elif e[i] == ")":
            deep -= 1
    raise ValueError(e)


def rhai(e, names):
    """A formula over the family's parameters as its code writes it."""
    e = choices(str(e))
    for n in sorted(names, key=len, reverse=True):
        e = re.sub(rf"(?<![\w.]){re.escape(n)}(?!\w)", "p." + re.sub(r"\W", "_", n), e)
    e = re.sub(r"(?<!\w)(sin|cos|tan)\(", r"\1d(", e)
    # whole numbers divide to whole numbers in Rhai
    return re.sub(r"/ (\d+)(?![\d.])", r"/ \1.0", e)


def stubs(joins, names):
    out = []
    for c, more in joins:
        if c["kind"] not in ("pipe", "duct", "conduit") or not more["back"]:
            continue
        x, y, z = (rhai(v, names) for v in c["at"])
        if "size" in c:
            s = rhai(c["size"], names)
            wall = 12 if c["kind"] == "duct" else 5
            outline, collar = f"ngon({s} / 2.0, 24)", f"ngon({s} / 2.0 + {wall}, 24)"
        else:
            w, d = rhai(c["width"], names), rhai(c["depth"], names)
            box = lambda k: f"rect(-({w}) / 2.0 - {k}, -({d}) / 2.0 - {k}, ({w}) / 2.0 + {k}, ({d}) / 2.0 + {k})"
            outline, collar = box(0), box(20)
        look = "Galvanized Steel" if c["kind"] == "duct" else "Black Steel" if c["kind"] == "conduit" else "White Steel" if c["domain"] in ("waste", "storm", "vent") else \
            "Brass" if c["domain"] == "gas" else "Copper" if c["domain"] == "refrigerant" else "Brushed Steel"
        out.append(f"// {c['name']}\no.push(mt(port([{x}, {y}, {z}], {list(FACING[more['to']])}, {rhai(more['back'], names)}, {outline}, {collar}), \"{look}\"));")
    return "\n".join(out)


def two(x, y, z, to="+y", size=15, back=40, gap=None):
    """Hot on the left and cold on the right, `gap` each side of `x`."""
    if gap is None:
        gap = 75
    return [hot((f"{x} - {gap}", y, z), to, size, back), cold((f"{x} + {gap}", y, z), to, size, back)]


def lamp(at, to="+z", load=10):
    return power(at, to, load, use="lighting")


CEILING = (0, 0, "Ceiling Height")
JOINS = {
    # kitchens and appliances: at the back, where the wall is
    "Sink Unit": [two(0, 0, 500, gap=100), waste((0, 0, 400), size=50)],
    "Induction Hob": [power((0, "-60 - Depth / 2", "Counter Height"), "-z", 7200)],
    "Gas Hob": [pipe("Gas", "gas", "in", (0, "-60 - Depth / 2", "Counter Height - 60"), "-z", 15, 60),
                power(("Width / 4", "-60 - Depth / 2", "Counter Height"), "-z", 10)],
    "Built-In Oven": [power((0, 0, "Bottom Height + 100"), load=3500)],
    "Range Cooker": [pipe("Gas", "gas", "in", ("Width / 2 - 100", 0, 500), "+y", 15), power(("-Width / 2 + 100", 0, 500), load=6000)],
    "Extractor Hood": [duct("Exhaust", "exhaust_air", "out", (0, -140, "Ceiling Height"), "+z", 150),
                       power((100, 0, "Ceiling Height - 200"), load=250)],
    "Fridge Freezer": [power((0, 0, 200), load=200)],
    "Under-Counter Fridge": [power((0, 0, 200), load=120)],
    "Dishwasher": [cold(("Width / 2 - 80", 0, 200)), waste(("Width / 2 - 160", 0, 200)), power(("-Width / 2 + 80", 0, 200), load=2200)],
    "Washing Machine": [cold(("Width / 2 - 100", 0, 750), size=20), waste(("Width / 2 - 200", 0, 750)),
                        power(("-Width / 2 + 100", 0, 750), load=2200)],
    "Tumble Dryer": [duct("Exhaust", "exhaust_air", "out", ("Width / 2 - 120", 0, 150), "+y", 100, back=30),
                     power(("-Width / 2 + 100", 0, 750), load=2600)],
    "Microwave Oven": [power((0, 0, "Counter Height + 100"), load=1400)],
    # one connector for the three of them: a family draws its load through one
    "Countertop Set": [power((10, -170, "Counter Height + 40"), load=2500)],
    "Barbecue": [pipe("Gas", "gas", "in", (200, "-Depth / 2", 700), "-z", 15, 80)],
    # bathrooms
    "Close-Coupled Toilet": [waste((0, 0, 180), size=100, back=60), cold(("Width / 2 - 60", 0, "Seat Height + 100"))],
    "Wall-Hung Toilet": [waste((0, 0, "Seat Height - 200"), size=100), cold((0, 0, "Seat Height - 70"), size=20, name="Flush water")],
    "Bidet": [two(0, 0, 320, gap=90), waste((0, 0, 260))],
    "Urinal": [cold((0, 0, "Lip Height + Height + 80"), back=10), waste((0, 0, "Lip Height + 80"), size=50)],
    "Pedestal Basin": [two(0, 0, "Height - 110", gap=90, back=80), waste((0, 0, "Height - 300"), size=32, back=100)],
    "Cloakroom Basin": [two("Width / 2 - 55", 0, "Height - 60", gap=22), waste((-20, 0, "Height - 315"), size=32)],
    "Trough Basin": [hot(("-Width / 2 + 40", 0, "Height + 160"), back=25), cold(("Width / 2 - 40", 0, "Height + 160"), back=25),
                     waste((0, "-Depth / 2", "Height - 240"), "-z", 40, 72)],
    "Vanity Unit": [two(0, 0, "Height - 250", gap=100), waste((0, 0, "Height - 350"))],
    "Double Vanity Unit": [[*two(x, 0, "Height - 250", gap=100), waste((x, 0, "Height - 350"))] for x in ("-Width / 4", "Width / 4")],
    "Oval Wall Basin": [two(0, 0, "Height - 60"), waste((0, 0, "Height - 255"), size=32)],
    "Rectangular Wall Basin": [two(0, 0, "Height - 60"), waste((0, 0, "Height - 255"), size=32)],
    **{f"Double {n} Wall Basin": [[*two(x, 0, "Height - 60"), waste((x, 0, "Height - 255"), size=32)] for x in ("-Width / 4", "Width / 4")]
       for n in ("Oval", "Rectangular")},
    "Freestanding Bath": [two(0, "Width / 2 + 90", -60, "-z", back=60, gap=22), waste((0, 0, -60), "-z", 40, 80)],
    "Built-In Bath": [hot(("-Length / 2", "-Width / 2 - 155", 950), "-x"), cold(("-Length / 2", "-Width / 2 - 5", 950), "-x"),
                      waste(("-Length / 2 + 260", "-Width / 2", 0), "-z", 40, 80)],
    "Corner Shower": [two(0, 0, 1100, back=10, gap=60), waste((0, "-Depth / 2", -80), "-z", 50, 100)],
    "Walk-In Shower": [two("Width / 2 - 330", 0, 1100, back=10, gap=60), waste(("Width / 2 - 67", "-Depth / 2", -80), "-z", 50, 100)],
    "Towel Radiator": [heating([("-Width / 2 + 18", -70, "Bottom Height - 50"), ("Width / 2 - 18", -70, "Bottom Height - 50")], "-z", back=55)],
    "Hand Dryer": [power((0, 0, "Bottom Height + 150"), load=1600)],
    "Mirror Cabinet": [lamp((0, 0, "Bottom Height + Height / 2"), "+y", 15)],
    "Toilet Cubicles": [waste(("-Cubicle Width * Cubicles / 2 + 100", -75, -80), "-z", 100, 90, name="Waste, the whole row"),
                        cold(("Cubicle Width * Cubicles / 2 - 100", -75, 1260), "+z", 25, 65, name="Cold water, the whole row")],
    # faucets: from under what they stand on, or out of the wall
    "Basin Mixer": [two(0, 0, "Mounting Height - 60", "-z", back=60, gap=14)],
    "Three-Hole Basin Faucet": [two(0, 0, "Mounting Height - 60", "-z", back=60, gap="Spread / 2")],
    "Kitchen Swan-Neck Faucet": [two(0, 0, "Mounting Height - 60", "-z", back=60, gap=14)],
    "Kitchen Bridge Faucet": [two(0, 0, "Mounting Height - 60", "-z", back=60, gap="Spread / 2")],
    "Wall Basin Faucet": [two(0, 0, "Mounting Height", back=8, gap="Spread / 2")],
    "Freestanding Bath Faucet": [two(0, 0, -60, "-z", back=60, gap=25)],
    "Thermostatic Shower Set": [two(0, 0, "Bar Height", back=10)],
    "Garden Faucet": [cold((0, 0, "Mounting Height"), size=20, back=8)],
    # heating and services
    "Panel Radiator": [heating([("-Width / 2 + 25", -60, 0), ("Width / 2 - 25", -60, 0)], "-z")],
    "Column Radiator": [heating([("-Section Width * Sections / 2 - 30", "-40 - Depth / 2", 105), ("Section Width * Sections / 2 + 30", "-40 - Depth / 2", 105)], ("-x", "+x"), back=50)],
    "Wall Boiler": [heating([(-130, -90, "Bottom Height - 200"), (130, -90, "Bottom Height - 200")], "-z", 20, source=True),
                    pipe("Hot water", "hot", "out", (-65, -90, "Bottom Height - 200"), "-z", 15),
                    pipe("Gas", "gas", "in", (0, -90, "Bottom Height - 200"), "-z", 20),
                    cold((65, -90, "Bottom Height - 200"), "-z"),
                    waste((190, -90, "Bottom Height - 100"), "-z", 20, 110, name="Condensate"),
                    duct("Flue", "exhaust_air", "out", (0, "-Depth / 2", "Bottom Height + Height + 180"), "+z", 100),
                    power(("Width / 2 - 60", 0, "Bottom Height + 60"), load=150)],
    "Hot Water Cylinder": [cold((60, 0, "Height + 90"), "+z", 25), pipe("Hot water", "hot", "out", (-60, 0, "Height + 90"), "+z", 25),
                           pipe("Recirculation", "recirculation", "in", (0, 70, "Height + 90"), "+z", 20),
                           heating([("Diameter / 2 + 40", 0, "Height * 0.3"), ("Diameter / 2 + 40", 0, "Height * 0.12")], "+x", 25, 70),
                           power((0, "-Diameter / 2 - 18", "Height * 0.4"), "-y", 3000)],
    "Wall Air Conditioner": [refrigerant(("Width / 2 - 60", 0, "Mounting Height + 60"), ("Width / 2 - 110", 0, "Mounting Height + 60"), "+y"),
                             waste(("Width / 2 - 170", 0, "Mounting Height + 45"), size=20, name="Condensate"),
                             power(("-Width / 2 + 80", 0, "Mounting Height + 100"), load=900)],
    "Heat Pump Outdoor Unit": [refrigerant(("Width / 2 + 30", "-Depth / 2", 220), ("Width / 2 + 30", "-Depth / 2", 160), "+x", back=60),
                               power(("Width / 2", "-Depth / 2", 400), "+x", 2500)],
    "Twin-Fan Heat Pump": [heating([("Width / 2 + 65", "-Depth * 0.35", "if(Feet, 110, 0) + 210"), ("Width / 2 + 65", "-Depth * 0.35", "if(Feet, 110, 0) + 130")], "+x", 32, source=True),
                           power(("Width / 2", "-Depth / 2", 600), "+x", 6000, 400, 3)],
    "Smoke Detector": [data(CEILING, "+z", "Alarm loop")],
    "Wood Stove": [duct("Flue", "exhaust_air", "out", (0, "-120 - Depth / 2", "if(Flue, Flue Height, Height) + 40"), "+z", 150)],
    "Classic Fireplace": [duct("Flue", "exhaust_air", "out", (0, 0, "Opening Height - 100"), "+y", 200, back=15)],
    "Suspended Fireplace": [duct("Flue", "exhaust_air", "out", CEILING, "+z", "Diameter * 0.2")],
    "Steel Chimney": [duct("Flue", "exhaust_air", "in", (0, 0, 450), "+y", "Diameter")],
    "Warm Air Furnace": [duct("Supply air", "supply_air", "out", (0, "95 - Depth / 2", "Height + Plenum Height + 40"), "+z", w="Width - 100", d="Depth - 290", back=60),
                         duct("Return air", "return_air", "in", ("-Width / 2 - 165", "50 - Depth / 2", "Height + Plenum Height + 40"), "+z", w=210, d="Depth - 300", back=60),
                         pipe("Gas", "gas", "in", ("Width / 2 + 90", "160 - Depth", "Height + 300"), "+z", 20),
                         duct("Flue", "exhaust_air", "out", ("110 - Width / 2", "130 - Depth", "Flue Height"), "+z", 120),
                         power(("Width / 2", "-Depth / 2", 300), "+x", 800)],
    # lights
    **{n: [lamp(CEILING, load=w)] for n, w in (("Dome Pendant", 12), ("Globe Cluster", 30), ("Ring Chandelier", 40), ("Ceiling Disc", 18),
                                               ("Track Spotlights", 28))},
    "Office Panel Light": [lamp((0, 0, "Ceiling Height + 6"), load=32)],
    "Linear Pendant": [lamp(("-Length * 0.35", 0, "Ceiling Height"), load=36)],
    "Recessed Downlight": [lamp((0, 0, "Ceiling Height + 85"), load=9)],
    "Tripod Floor Lamp": [lamp((0, 0, "Height - 350"), "-z", 12)],
    "Arc Floor Lamp": [lamp((160, 0, 30), "+x", 12)],
    "Table Lamp": [lamp((0, 0, "Table Height"), "-z", 9)],
    "Desk Lamp": [lamp((0, 0, "Table Height"), "-z", 9)],
    "Half-Moon Wall Light": [lamp((0, 0, "Mounting Height"), "+y", 9)],
    "Double Globe Wall Light": [lamp((0, 0, "Mounting Height"), "+y", 10)],
    "Street Lamp": [lamp((0, 0, 0), "-z", 60)],
    "Lit Bollard": [lamp((0, 0, 0), "-z", 12)],
    # what else is plugged in or piped
    "Aquarium": [power((0, 0, 200), load=150)],
    "Treadmill": [power((0, 0, 125), load=2200)],
    "Wall Television": [power((-100, 0, "Centre Height"), load=150), data((100, 0, "Centre Height"))],
    "Hi-Fi Set": [power((0, 0, 250), load=300), data((60, 0, 250))],
    "Copier": [power((-100, 0, 300), load=1500), data((100, 0, 300))],
    "Media Unit": [power((-60, 0, 200), load=300), data((60, 0, 200))],
    "Workstation Bench": [power(("Places Along * Desk Width / 2 - 20", 0, "Height - 150"), "+x", 1200), data(("Places Along * Desk Width / 2 - 20", 0, "Height - 60"), "+x")],
    "Sit-Stand Desk": [power((0, 0, "Height - 12"), load=250)],
    "Hot Tub": [power(("Width / 2", 0, "Height - 30"), "+x", 6000), waste(("Width / 2 + 40", "Depth / 4", 100), "+x", 40, 80, name="Drain")],
    "Garden Pool": [pipe("Return to the filter", "other", "out", ("-Length / 2 - 190", 0, -250), "-x", 50),
                    pipe("Inlet from the filter", "other", "in", ("Length / 2 + 190", 0, -500), "+x", 50),
                    waste((0, 0, "-Depth Below - 190"), "-z", 80, name="Main drain")],
    "Tiered Fountain": [cold((60, 0, -60), "-z", 20, 70), waste((-60, 0, -60), "-z", 50, 70), power((0, 60, 0), "-z", 120)],
    # doors a motor opens
    "Automatic Sliding Entrance": [power((0, 0, "Door Height + 160"), "+z", 250)],
    "Roller Shutter": [power(("Width / 2 + 125", "-Wall Thickness / 2 - 45", 1200), "-z", 750)],
    "High-Speed Door": [power(("Width / 2 + 170", "-Wall Thickness / 2 - 210", "Height + 210"), "+x", 1500)],
    "Sectional Garage Door": [power(("Width / 2", "-Wall Thickness / 2 - 90", "Height + 170"), "+x", 500)],
}
