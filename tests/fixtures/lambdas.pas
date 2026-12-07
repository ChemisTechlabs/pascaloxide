procedure Main;
begin
  a := 
    procedure
    begin
    end;

  b := 
    function(a,b:c): d
    begin
      Result := 42;
    end;

  c := 
    (
      function(a:b): b
      begin
        Result := a;
      end
    )(42);
end;
