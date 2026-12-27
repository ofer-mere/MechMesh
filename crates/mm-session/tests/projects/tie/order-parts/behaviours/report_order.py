"""Puts out the order in which arrivals came. In the project `tie` it must be "a b" at every instant."""

import mechmesh


def build(part):
    ports = []
    instants = other = 0

    def report():
        nonlocal instants, other
        order = " ".join(ports)
        ports.clear()
        instants += 1
        other += order != "a b"
        part.output("order", order)
        part.output("instants", instants)
        part.output("other_orders", other)

    def arrived(port):
        if not ports:
            part.after(0, report)  # after everything that arrives in this instant
        ports.append(port)

    for port in ("a", "b"):
        part.on_bytes(port, lambda data, port=port: arrived(port))


mechmesh.run(build)
