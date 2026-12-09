Feature: Prepare a statement once and run it many times
  As a script author with a hot loop
  I want to keep a statement and run it again with new values
  So that I do not pass the SQL, or pay for parsing it, on every call

  Background:
    Given an open in-memory database
    And I ran "CREATE TABLE t (id INTEGER PRIMARY KEY, v TEXT)"

  Scenario: A statement runs again with new values
    Given a statement "INSERT INTO t (v) VALUES (?)"
    When I execute the statement once for each of "a", "b", "c"
    Then I get the value 3

  Scenario: A statement made before other rows were written still runs
    Given a statement "INSERT INTO t (v) VALUES (?)"
    And I ran "INSERT INTO t (v) VALUES ('seed')"
    When I execute the statement with "a"
    Then I get the value 1

  Scenario: A prepared select reads rows
    Given I ran "INSERT INTO t (v) VALUES (?)" with "a"
    And I ran "INSERT INTO t (v) VALUES (?)" with "b"
    And a statement "SELECT id, v FROM t WHERE v = ?"
    When I query the statement with "b"
    Then I get the value { { id = 2, v = "b" } }

  Scenario: A prepared select one reads the first row
    Given I ran "INSERT INTO t (v) VALUES (?)" with "a"
    And a statement "SELECT id, v FROM t WHERE id = ?"
    When I query one of the statement with 1
    Then I get the value { id = 1, v = "a" }

  Scenario: A prepared select one that matches nothing is nil with no error
    Given a statement "SELECT id FROM t WHERE id = ?"
    When I query one of the statement with 99
    Then I get no row and no error

  Scenario: A statement with no placeholders takes no values
    Given I ran "INSERT INTO t (v) VALUES ('a')"
    And a statement "SELECT count(*) AS n FROM t"
    When I query one of the statement
    Then I get the value { n = 1 }

  Scenario: A statement's SQL is not checked when it is prepared
    Given a statement "SELEC 1"
    When I query the statement
    Then the error kind is "sql"
    And the error op is "rusqlite.Statement:query"

  Scenario: A statement names itself, not the database, in its errors
    Given a statement "NOT VALID SQL"
    When I execute the statement
    Then the error op is "rusqlite.Statement:execute"

  Scenario: A statement refuses the wrong number of values
    Given a statement "INSERT INTO t (v) VALUES (?)"
    When I execute the statement
    Then the error kind is "parameter_count"
    And the error field given is 0
    And the error field expected is 1

  Scenario: A statement shares the database's connection, so a closed database closes it
    Given a statement "SELECT 1 AS one"
    And the database is closed
    When I query the statement
    Then the error kind is "closed"

  Scenario: A statement of a closed database names its own op when it fails
    Given a statement "SELECT 1 AS one"
    And the database is closed
    When I query one of the statement
    Then the error op is "rusqlite.Statement:query_one"

  Scenario: A statement's rows are the connection's: the database sees what the statement wrote
    Given a statement "INSERT INTO t (v) VALUES (?)"
    And I ran "INSERT INTO t (v) VALUES ('first')"
    When I execute the statement once for each of "a", "b"
    Then I get the value 2
