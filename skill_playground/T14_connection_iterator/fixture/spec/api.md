# Widget API

## List widgets
GET /widgets returns every visible widget.
The caller must have an authenticated session.

## Create widget
POST /widgets creates a widget from the JSON body.
The caller must have the editor role.

## Delete widget
DELETE /widgets/{id} removes one widget.
The caller must have the administrator role.
