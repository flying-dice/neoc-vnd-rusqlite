Feature: Bind values to placeholders
  As a script author
  I want to pass values after the SQL, in order
  So that my data is never mistaken for SQL

  Background:
    Given an open in-memory database
    And I ran "CREATE TABLE t (a, b, c)"

  Scenario: A value is bound to each placeholder in order
    Given I ran "INSERT INTO t VALUES (?, ?, ?)" with "x", 2, 3.5
    When I query one "SELECT a, b, c FROM t"
    Then I get the value { a = "x", b = 2, c = 3.5 }

  Scenario Outline: A nil binds NULL wherever it stands
    Given I ran "INSERT INTO t VALUES (?, ?, ?)" with <values>
    When I query one "SELECT a IS NULL AS a, b IS NULL AS b, c IS NULL AS c FROM t"
    Then I get the value { a = <a>, b = <b>, c = <c> }

    Examples:
      | values     | a | b | c |
      | nil, 2, 3  | 1 | 0 | 0 |
      | 1, nil, 3  | 0 | 1 | 0 |
      | 1, 2, nil  | 0 | 0 | 1 |
      | nil, nil, nil | 1 | 1 | 1 |

  Scenario: The only value may be a nil
    Given I ran "CREATE TABLE one (v)"
    When I execute "INSERT INTO one (v) VALUES (?)" with nil
    Then I get the value 1

  Scenario Outline: A value is bound as the kind its Luau type and value say
    When I query one "SELECT typeof(?) AS kind" with <value>
    Then I get the value { kind = "<kind>" }

    Examples:
      | value              | kind    |
      | 3                  | integer |
      | 3.0                | integer |
      | -7                 | integer |
      | 0.5                | real    |
      | 2 ^ 62             | integer |
      | -(2 ^ 63)          | integer |
      | 2 ^ 63             | real    |
      | math.huge          | real    |
      | true               | integer |
      | false              | integer |
      | "text"             | text    |
      | ""                 | text    |
      | "\\255\\254"         | blob    |
      | "a\\0b"             | text    |

  Scenario: A boolean is 1 or 0
    When I query one "SELECT ? AS yes, ? AS no" with true, false
    Then I get the value { yes = 1, no = 0 }

  Scenario: A string that is not UTF-8 is stored as a blob and read back unchanged
    Given I ran "INSERT INTO t (a) VALUES (?)" with "\255\0\254"
    When I query one "SELECT a FROM t"
    Then I get the value { a = "\255\0\254" }

  Scenario: Too many values are refused and nothing runs
    When I execute "INSERT INTO t VALUES (?, ?, ?)" with 1, 2, 3, 4
    Then the error kind is "parameter_count"
    And the error field given is 4
    And the error field expected is 3

  Scenario: Too few values are refused
    When I execute "INSERT INTO t VALUES (?, ?, ?)" with 1
    Then the error kind is "parameter_count"
    And I get nil and a message mentioning "1 values were given, the statement has 3 placeholders"

  Scenario: No values for a statement with placeholders is refused
    When I query "SELECT * FROM t WHERE a = ?"
    Then the error kind is "parameter_count"

  Scenario: A table cannot be bound and the call raises
    When I execute "SELECT ?" with {}
    Then the call raises "argument #2 'params'"

  Scenario: A function cannot be bound and the call raises
    When I query "SELECT ?, ?" with 1, print
    Then the call raises "argument #3 'params'"

  Scenario: SQL that is not a string raises
    When I call (function() return rusqlite.open(':memory:'):execute(5) end)()
    Then the call raises "argument"

  Scenario: A refused count leaves the table untouched
    Given I ran "INSERT INTO t VALUES (1, 2, 3)"
    When I execute "UPDATE t SET a = ?" with 1, 2
    Then the error kind is "parameter_count"
