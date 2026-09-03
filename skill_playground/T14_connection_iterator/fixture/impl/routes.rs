pub fn list_widgets(user: &User) -> Result<Vec<Widget>> {
    require_session(user)?;
    Ok(load_visible_widgets(user))
}

pub fn create_widget(user: &User, body: Json) -> Result<Widget> {
    require_role(user, Role::Editor)?;
    Ok(insert_widget(body))
}

pub fn delete_widget(user: &User, id: WidgetId) -> Result<()> {
    require_role(user, Role::Administrator)?;
    delete_widget_by_id(id)
}
