ALTER TABLE projects ADD COLUMN name TEXT;
ALTER TABLE projects ADD COLUMN color TEXT;
ALTER TABLE projects ADD COLUMN glyph TEXT;
ALTER TABLE projects ADD COLUMN rail_position INTEGER;
CREATE UNIQUE INDEX projects_rail_position_idx ON projects (rail_position) WHERE rail_position IS NOT NULL;
