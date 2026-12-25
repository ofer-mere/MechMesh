"""What only this made-up chip does. The rest comes from its register map.

EXAMPLE of a place, not of a finished interface: how the engine calls product code is not
decided. The form below is the one that experiment 24 used."""


def build(part, r):
    def measure():
        r["temperature"] = round(part.world("temperature") * 100)      # one step is 0.01 degC
    part.every(0.1, measure)
