def notify(order): return send_receipt(order.email)
def allocate(order): return warehouse.hold(order.items)
